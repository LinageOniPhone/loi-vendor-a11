#include "fake.h"
#include "Haptics.h"
#include <future>
using aidl::android::hardware::audio::core::alsa::Haptics;
using namespace std::chrono_literals;
int main() {
    auto& h = Haptics::get();
    auto wave = h.pulse(5000, 5);
    assert(wave.size() == 4800 && !wave.front() && !wave.back());
    for (int v : wave) assert(std::abs(v) <= 8191);
    std::promise<void> idle, mixed, limited, stalled;
    assert(h.play(h.pulse(20, 1), [&]{ idle.set_value(); }) == 20);
    assert(idle.get_future().wait_for(1s) == std::future_status::ready);
    assert(played && !enabled);
    h.streamStarting();
    assert(h.play(h.pulse(20, 1), [&]{ mixed.set_value(); }, true) == 20);
    for (int i = 0; !h.needsFrames() && i < 100; ++i) std::this_thread::sleep_for(1ms);
    assert(h.needsFrames() && enabled);
    std::vector<int16_t> frames(960*4, 42);
    h.setAmplitude(0.5f);
    h.fill(frames.data(), 960);
    auto expected = h.pulse(20, 1);
    for (int i = 0; i < 960; ++i) {
        for (int j = 0; j < 3; ++j) assert(frames[4*i+j] == 42);
        assert(frames[4*i+3] == expected[i] / 2);
    }
    assert(mixed.get_future().wait_for(1s) == std::future_status::ready && !enabled);
    assert(h.play(wave, [&]{ limited.set_value(); }) == 0);
    assert(limited.get_future().wait_for(1s) == std::future_status::ready);
    h.play(h.pulse(10, 1), [&]{ stalled.set_value(); });
    assert(stalled.get_future().wait_for(1s) == std::future_status::ready && !enabled);
    h.streamStopped();
}
