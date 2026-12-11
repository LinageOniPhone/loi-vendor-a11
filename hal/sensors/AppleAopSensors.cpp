// SPDX-License-Identifier: Apache-2.0

#include <V2_1/SubHal.h>
#include <android-base/file.h>
#include <android-base/logging.h>
#include <android-base/strings.h>
#include <android-base/unique_fd.h>
#include <fcntl.h>
#include <unistd.h>

#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <thread>

namespace android::hardware::sensors::V2_1::implementation {
namespace {

namespace fs = std::filesystem;
using namespace std::chrono_literals;
using base::unique_fd;
using V1_0::MetaDataEventType;
using V1_0::OperationMode;
using V1_0::RateLevel;
using V1_0::Result;
using V1_0::SensorStatus;
using V1_0::SharedMemInfo;

constexpr int32_t kMinDelayUs = 10000;
constexpr int32_t kMaxDelayUs = 1000000;
constexpr int64_t kDefaultDelayNs = 100000000;

struct Descriptor {
  int32_t handle;
  const char *driver;
  const char *channel;
  const char *label;
  const char *typeName;
  SensorType type;
  float maxRange;
  float conversion;
};

constexpr std::array kSensors = {
    Descriptor{1, "apple-aop-accel", "accel", "Apple AOP Accelerometer",
               "android.sensor.accelerometer", SensorType::ACCELEROMETER,
               156.91f, 1.0f},
    Descriptor{2, "apple-aop-gyro", "anglvel", "Apple AOP Gyroscope",
               "android.sensor.gyroscope", SensorType::GYROSCOPE, 34.91f, 1.0f},
    Descriptor{3, "apple-aop-compass", "magn", "Apple AOP Magnetic Field",
               "android.sensor.magnetic_field", SensorType::MAGNETIC_FIELD,
               1000.0f, 100.0f},
    Descriptor{4, "apple-aop-pressure", "pressure", "Apple AOP Barometer",
               "android.sensor.pressure", SensorType::PRESSURE, 1100.0f, 10.0f},
};

std::string readAttribute(const fs::path &path) {
  std::string value;
  return base::ReadFileToString(path.string(), &value) ? base::Trim(value) : "";
}

bool writeAttribute(const fs::path &path, const std::string &value) {
  // Open sysfs attributes without creating or truncating files.
  unique_fd fd(open(path.c_str(), O_WRONLY | O_CLOEXEC));
  if (fd.ok() && base::WriteStringToFd(value, fd))
    return true;
  PLOG(ERROR) << "Unable to write " << path.string();
  return false;
}

struct Sensor {
  const Descriptor *spec;
  fs::path sysfs;
  fs::path node;
  float scale;
  int64_t periodNs = kDefaultDelayNs;
  unique_fd fd;

  bool scalar() const { return spec->type == SensorType::PRESSURE; }
  size_t timestampOffset() const { return scalar() ? 8 : 16; }

  SensorInfo info() const {
    SensorInfo result{};
    result.sensorHandle = spec->handle;
    result.name = spec->label;
    result.vendor = "Apple";
    result.version = 1;
    result.type = spec->type;
    result.typeAsString = spec->typeName;
    result.maxRange = spec->maxRange;
    result.resolution = scale;
    result.minDelay = kMinDelayUs;
    result.maxDelay = kMaxDelayUs;
    return result;
  }

  bool writePeriod(int64_t ns) const {
    char rate[32];
    snprintf(rate, sizeof(rate), "%.6f", 1e9 / static_cast<double>(ns));
    return writeAttribute(sysfs / "sampling_frequency", rate);
  }

  bool start() {
    if (!writeAttribute(sysfs / "buffer/enable", "0") ||
        !writeAttribute(sysfs / "current_timestamp_clock", "boottime") ||
        !writeAttribute(sysfs / "buffer/length", "32") ||
        !writePeriod(periodNs)) {
      return false;
    }

    const auto scan = sysfs / "scan_elements";
    auto enableChannel = [&](const std::string &name, const char *type,
                             size_t index) {
      const auto stem = (scan / ("in_" + name)).string();
      return readAttribute(stem + "_type") == type &&
             readAttribute(stem + "_index") == std::to_string(index) &&
             writeAttribute(stem + "_en", "1");
    };
    const std::string channel = spec->channel;
    if (scalar()) {
      if (!enableChannel(channel, "le:u32/32>>0", 0))
        return false;
    } else {
      const std::array axes = {"_x", "_y", "_z"};
      for (size_t axis = 0; axis < axes.size(); ++axis) {
        if (!enableChannel(channel + axes[axis], "le:s32/32>>0", axis))
          return false;
      }
    }
    if (!enableChannel("timestamp", "le:s64/64>>0", scalar() ? 1 : 3))
      return false;

    unique_fd opened(open(node.c_str(), O_RDONLY | O_NONBLOCK | O_CLOEXEC));
    if (!opened.ok()) {
      PLOG(ERROR) << "Unable to open " << node.string();
      return false;
    }
    if (!writeAttribute(sysfs / "buffer/enable", "1"))
      return false;
    fd = std::move(opened);
    return true;
  }

  bool stop() {
    if (!fd.ok())
      return true;
    if (!writeAttribute(sysfs / "buffer/enable", "0"))
      return false;
    fd.reset();
    return true;
  }

  void readEvents(std::vector<Event> &events) const {
    const size_t scanBytes = timestampOffset() + sizeof(int64_t);
    std::array<char, 32 * 24> data{};
    const ssize_t bytes =
        TEMP_FAILURE_RETRY(read(fd, data.data(), scanBytes * 32));
    if (bytes < 0 && errno != EAGAIN)
      PLOG(WARNING) << "Reading " << node.string();
    for (ssize_t offset = 0;
         bytes >= 0 && offset + static_cast<ssize_t>(scanBytes) <= bytes;
         offset += scanBytes) {
      const char *sample = data.data() + offset;
      Event event{};
      event.sensorHandle = spec->handle;
      event.sensorType = spec->type;
      memcpy(&event.timestamp, sample + timestampOffset(),
             sizeof(event.timestamp));
      if (scalar()) {
        uint32_t raw;
        memcpy(&raw, sample, sizeof(raw));
        event.u.scalar = raw * scale;
      } else {
        std::array<int32_t, 3> raw;
        memcpy(raw.data(), sample, sizeof(raw));
        // The A11 AOP accel reports gravitational acceleration. Android reports
        // proper acceleration: upright gives positive Y, screen-up gives
        // positive Z.
        const float factor =
            spec->type == SensorType::ACCELEROMETER ? -scale : scale;
        event.u.vec3 = {raw[0] * factor, raw[1] * factor, raw[2] * factor,
                        spec->type == SensorType::MAGNETIC_FIELD
                            ? SensorStatus::UNRELIABLE
                            : SensorStatus::ACCURACY_HIGH};
      }
      events.push_back(event);
    }
  }
};

std::vector<Sensor> findSensors() {
  std::vector<Sensor> sensors;
  std::error_code error;
  for (fs::directory_iterator it("/sys/bus/iio/devices", error), end;
       !error && it != end; it.increment(error)) {
    const auto sysfs = it->path();
    const auto filename = sysfs.filename().string();
    if (!filename.starts_with("iio:device"))
      continue;
    const auto name = readAttribute(sysfs / "name");
    for (const auto &spec : kSensors) {
      if (name != spec.driver)
        continue;
      const auto node = "/dev" / fs::path(filename);
      const auto value =
          readAttribute(sysfs / ("in_" + std::string(spec.channel) + "_scale"));
      char *endPtr;
      float scale = strtof(value.c_str(), &endPtr) * spec.conversion;
      if (endPtr == value.c_str() || *endPtr || !std::isfinite(scale) ||
          scale <= 0 || access(node.c_str(), R_OK) != 0) {
        LOG(WARNING) << "Skipping incomplete IIO device " << filename;
        continue;
      }
      if (std::ranges::any_of(sensors, [&](const auto &s) {
            return s.spec->handle == spec.handle;
          })) {
        LOG(WARNING) << "Ignoring duplicate IIO sensor " << name;
        continue;
      }
      sensors.push_back({&spec, sysfs, node, scale, kDefaultDelayNs, {}});
    }
  }
  std::ranges::sort(sensors, {},
                    [](const Sensor &s) { return s.spec->handle; });
  return sensors;
}

class AppleAopSensors final : public ISensorsSubHal {
public:
  // HalProxy snapshots the list before the framework initializes its queues.
  AppleAopSensors() : sensors_(findSensors()) {}

  ~AppleAopSensors() override {
    {
      const std::lock_guard guard(mutex_);
      stopping_ = true;
      stateChanged_.notify_all();
    }
    if (worker_.joinable())
      worker_.join();
    for (auto &sensor : sensors_)
      sensor.stop();
  }

  Return<Result> initialize(const sp<IHalProxyCallback> &callback) override {
    if (!callback)
      return Result::BAD_VALUE;
    const std::lock_guard guard(mutex_);
    for (auto &sensor : sensors_) {
      if (!sensor.stop())
        return Result::INVALID_OPERATION;
    }
    callback_ = callback;
    if (!worker_.joinable()) {
      worker_ = std::thread([this] { run(); });
    }
    for (auto &sensor : sensors_)
      sensor.periodNs = kDefaultDelayNs;
    stateChanged_.notify_all();
    return Result::OK;
  }

  Return<void> getSensorsList_2_1(getSensorsList_2_1_cb callback) override {
    const std::lock_guard guard(mutex_);
    std::vector<SensorInfo> infos;
    for (const auto &sensor : sensors_)
      infos.push_back(sensor.info());
    callback(infos);
    return Void();
  }

  Return<Result> setOperationMode(OperationMode mode) override {
    return mode == OperationMode::NORMAL ? Result::OK
                                         : Result::INVALID_OPERATION;
  }

  Return<Result> activate(int32_t handle, bool enabled) override {
    const std::lock_guard guard(mutex_);
    auto *sensor = find(handle);
    if (!sensor)
      return Result::BAD_VALUE;
    if (sensor->fd.ok() == enabled)
      return Result::OK;
    if (!(enabled ? sensor->start() : sensor->stop()))
      return Result::INVALID_OPERATION;
    stateChanged_.notify_all();
    return Result::OK;
  }

  Return<Result> batch(int32_t handle, int64_t periodNs,
                       int64_t latencyNs) override {
    const std::lock_guard guard(mutex_);
    auto *sensor = find(handle);
    if (!sensor || periodNs < 0 || latencyNs < 0)
      return Result::BAD_VALUE;
    periodNs = std::clamp<int64_t>(periodNs, kMinDelayUs * 1000LL,
                                   kMaxDelayUs * 1000LL);
    if (sensor->fd.ok() && !sensor->writePeriod(periodNs))
      return Result::INVALID_OPERATION;
    // No buffering beyond the kernel delivery queue. Deliver available samples
    // promptly.
    sensor->periodNs = periodNs;
    return Result::OK;
  }

  Return<Result> flush(int32_t handle) override {
    const std::lock_guard guard(mutex_);
    auto *sensor = find(handle);
    if (!sensor || !sensor->fd.ok())
      return Result::BAD_VALUE;
    std::vector<Event> events;
    sensor->readEvents(events);
    Event done{};
    done.sensorHandle = handle;
    done.sensorType = SensorType::META_DATA;
    done.u.meta.what = MetaDataEventType::META_DATA_FLUSH_COMPLETE;
    events.push_back(done);
    callback_->postEvents(events, callback_->createScopedWakelock(false));
    return Result::OK;
  }

  Return<Result> injectSensorData_2_1(const Event &) override {
    return Result::INVALID_OPERATION;
  }

  Return<void>
  registerDirectChannel(const SharedMemInfo &,
                        registerDirectChannel_cb callback) override {
    callback(Result::INVALID_OPERATION, -1);
    return Void();
  }

  Return<Result> unregisterDirectChannel(int32_t) override {
    return Result::INVALID_OPERATION;
  }

  Return<void> configDirectReport(int32_t, int32_t, RateLevel,
                                  configDirectReport_cb callback) override {
    callback(Result::INVALID_OPERATION, 0);
    return Void();
  }

  Return<void> debug(const hidl_handle &,
                     const hidl_vec<hidl_string> &) override {
    return Void();
  }
  const std::string getName() override { return "AppleAopIioSensors"; }

private:
  Sensor *find(int32_t handle) {
    const auto it = std::ranges::find_if(
        sensors_, [&](const auto &s) { return s.spec->handle == handle; });
    return it == sensors_.end() ? nullptr : &*it;
  }

  void run() {
    std::unique_lock lock(mutex_);
    auto active = [&] {
      return std::ranges::any_of(sensors_,
                                 [](const auto &s) { return s.fd.ok(); });
    };
    while (!stopping_) {
      stateChanged_.wait(lock, [&] { return stopping_ || active(); });
      if (stopping_)
        break;
      std::vector<Event> events;
      for (const auto &sensor : sensors_) {
        if (sensor.fd.ok())
          sensor.readEvents(events);
      }
      if (!events.empty())
        callback_->postEvents(events, callback_->createScopedWakelock(false));
      stateChanged_.wait_for(lock, 10ms);
    }
  }

  std::mutex mutex_;
  std::condition_variable stateChanged_;
  std::vector<Sensor> sensors_;
  sp<IHalProxyCallback> callback_;
  bool stopping_ = false;
  std::thread worker_;
};
} // namespace
} // namespace android::hardware::sensors::V2_1::implementation

::android::hardware::sensors::V2_1::implementation::ISensorsSubHal *
sensorsHalGetSubHal_2_1(uint32_t *version) {
  static ::android::hardware::sensors::V2_1::implementation::AppleAopSensors
      sensors;
  *version = SUB_HAL_2_1_VERSION;
  return &sensors;
}
