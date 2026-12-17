/*
 * Copyright (C) 2025 The Android Open Source Project
 * Copyright (C) 2026 LinageOniPhone
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 */

#include <chrono>
#include <memory>
#include <string>
#include <string_view>
#include <thread>

#include <cutils/properties.h>
#include <errno.h>
#include <fcntl.h>
#include <termios.h>
#include <unistd.h>

#include <android-base/properties.h>

#include <android/binder_interface_utils.h>
#include <android/binder_manager.h>
#include <android/binder_process.h>

#include "AtChannel.h"
#include "ImsMedia.h"
#include "RadioConfig.h"
#include "RadioData.h"
#include "RadioIms.h"
#include "RadioMessaging.h"
#include "RadioModem.h"
#include "RadioNetwork.h"
#include "RadioSim.h"
#include "RadioVoice.h"
#include "Sap.h"

#include "debug.h"

namespace {
using ::android::base::unique_fd;
namespace impl = ::aidl::android::hardware::radio::implementation;

std::string getInstanceName(const std::string_view descriptor,
                            const std::string_view slot) {
    std::string result(descriptor.data(), descriptor.size());
    result.append(1, '/');
    result.append(slot.data(), slot.size());
    return result;
}

template <class S> std::shared_ptr<S> registerService(
        const std::string_view instanceSuffix,
        std::shared_ptr<impl::AtChannel> atChannel) {
    auto service = ndk::SharedRefBase::make<S>(std::move(atChannel));
    const std::string instanceName = getInstanceName(S::descriptor, instanceSuffix);

    if (AServiceManager_addService(service->asBinder().get(),
                                   instanceName.c_str()) != STATUS_OK) {
        return FAILURE_V(nullptr, "Failed to register: '%s'",
                         instanceName.c_str());
    }

    return service;
}

template <class T> void addResponseSink(impl::AtChannel& atChannel,
                                        const std::shared_ptr<T>& strongObject,
                                        void(T::*method)(const impl::AtResponsePtr&)) {
    std::weak_ptr<T> weakObject(strongObject);

    atChannel.addResponseSink([weakObject = std::move(weakObject), method]
                              (const impl::AtResponsePtr& response) -> bool {
        if (const auto strongObject = weakObject.lock()) {
            (*strongObject.*method)(response);
            return true;
        } else {
            return false;
        }
    });
}

unique_fd openModemAtChannel(const std::string& devicePath) {
    // Wait gracefully while iosm stages ICE17 firmware and exposes /dev/wwan0at0.
    while (true) {
        int fd = ::open(devicePath.c_str(), O_RDWR | O_NOCTTY);
        if (fd >= 0) {
            struct termios tio;
            if (::tcgetattr(fd, &tio) == 0) {
                ::cfmakeraw(&tio);
                ::tcsetattr(fd, TCSANOW, &tio);
            }
            RLOGI("Opened Apple ICE AT channel '%s' (fd=%d)", devicePath.c_str(), fd);
            return unique_fd(fd);
        }
        if (errno != ENOENT && errno != ENODEV && errno != EAGAIN && errno != EBUSY) {
            RLOGW("Waiting for AT device '%s': %s (%d)",
                  devicePath.c_str(), strerror(errno), errno);
        }
        std::this_thread::sleep_for(std::chrono::seconds(1));
    }
}

int mainImpl(impl::AtChannel::HostChannelFactory hostChannelFactory) {
    using impl::AtChannel;
    using impl::ImsMedia;
    using impl::RadioConfig;
    using impl::RadioData;
    using impl::RadioIms;
    using impl::RadioMessaging;
    using impl::RadioModem;
    using impl::RadioNetwork;
    using impl::RadioSim;
    using impl::RadioVoice;
    using impl::Sap;

    using namespace std::literals;

    auto initSequence = [](const AtChannel::RequestPipe pipe,
                           AtChannel::Conversation& conversation) -> bool {
        struct InitCmd {
            std::string_view cmd;
            bool required;
        };
        static const InitCmd initCmds[] = {
            {"ATE0Q0V1"sv, true},
            {"AT+CMEE=1"sv, true},
            {"AT+CREG=2"sv, false},
            {"AT+CGREG=2"sv, false},
            {"AT+CEREG=2"sv, false},
            {"AT+CCWA=1"sv, false},
            {"AT+CMOD=0"sv, false},
            {"AT+CMUT=0"sv, false},
            {"AT+CSSN=0,1"sv, false},
            {"AT+COLP=0"sv, false},
            {"AT+CSCS=\"HEX\""sv, false},
            {"AT+CUSD=1"sv, false},
            {"AT+CGEREP=1,0"sv, false},
            {"AT+CMGF=0"sv, false},
            {"AT+CFUN?"sv, false},
        };

        for (const auto& entry : initCmds) {
            using impl::AtResponse;
            using impl::AtResponsePtr;
            using OK = AtResponse::OK;
            using CmeError = AtResponse::CmeError;

            const AtResponsePtr response =
                conversation(pipe, entry.cmd,
                             [](const AtResponse& response) -> bool {
                                 return response.holds<OK>() ||
                                        response.holds<CmeError>();
                             });

            if (!response) {
                if (entry.required) {
                    RLOGE("Required AT init command '%.*s' timed out",
                          int(entry.cmd.size()), entry.cmd.data());
                    return false;
                }
                RLOGW("Optional AT init command '%.*s' timed out; continuing",
                      int(entry.cmd.size()), entry.cmd.data());
            } else if (!response->isOK()) {
                if (entry.required) {
                    response->unexpected(__func__, "initSequence");
                    return false;
                }
                RLOGW("Optional AT init command '%.*s' returned non-OK; continuing",
                      int(entry.cmd.size()), entry.cmd.data());
            }
        }

        RLOGI("Apple ICE AT channel initialized");
        return true;
    };

    const auto atChannel = std::make_shared<AtChannel>(std::move(hostChannelFactory),
                                                       std::move(initSequence));

    static constexpr std::string_view kDefaultInstance = "default"sv;
    static constexpr std::string_view kSlot1Instance = "slot1"sv;

    ABinderProcess_setThreadPoolMaxThreadCount(2);
    ABinderProcess_startThreadPool();

    const auto imsMedia = registerService<ImsMedia>(kDefaultInstance, atChannel);
    if (!imsMedia) return EXIT_FAILURE;

    const auto radioConfig = registerService<RadioConfig>(kDefaultInstance, atChannel);
    if (!radioConfig) return EXIT_FAILURE;

    const auto radioData = registerService<RadioData>(kSlot1Instance, atChannel);
    if (!radioData) return EXIT_FAILURE;

    const auto radioIms = registerService<RadioIms>(kSlot1Instance, atChannel);
    if (!radioIms) return EXIT_FAILURE;

    const auto radioMessaging = registerService<RadioMessaging>(kSlot1Instance, atChannel);
    if (!radioMessaging) return EXIT_FAILURE;

    const auto radioModem = registerService<RadioModem>(kSlot1Instance, atChannel);
    if (!radioModem) return EXIT_FAILURE;

    const auto radioNetwork = registerService<RadioNetwork>(kSlot1Instance, atChannel);
    if (!radioNetwork) return EXIT_FAILURE;

    const auto radioSim = registerService<RadioSim>(kSlot1Instance, atChannel);
    if (!radioSim) return EXIT_FAILURE;

    const auto radioVoice = registerService<RadioVoice>(kSlot1Instance, atChannel);
    if (!radioVoice) return EXIT_FAILURE;

    const auto sap = registerService<Sap>(kSlot1Instance, atChannel);
    if (!sap) return EXIT_FAILURE;

    addResponseSink(*atChannel, imsMedia, &ImsMedia::atResponseSink);
    addResponseSink(*atChannel, radioConfig, &RadioConfig::atResponseSink);
    addResponseSink(*atChannel, radioData, &RadioData::atResponseSink);
    addResponseSink(*atChannel, radioIms, &RadioIms::atResponseSink);
    addResponseSink(*atChannel, radioMessaging, &RadioMessaging::atResponseSink);
    addResponseSink(*atChannel, radioModem, &RadioModem::atResponseSink);
    addResponseSink(*atChannel, radioNetwork, &RadioNetwork::atResponseSink);
    addResponseSink(*atChannel, radioSim, &RadioSim::atResponseSink);
    addResponseSink(*atChannel, radioVoice, &RadioVoice::atResponseSink);
    addResponseSink(*atChannel, sap, &Sap::atResponseSink);

    RLOGI("Apple ICE Radio AIDL service operational");
    ABinderProcess_joinThreadPool();
    return EXIT_FAILURE;
}

}  // namespace

int main(int /*argc*/, char** /*argv*/) {
    std::string devicePath =
        android::base::GetProperty("vendor.loi.radio.at_device", "/dev/wwan0at0");
    return mainImpl([devicePath = std::move(devicePath)]() {
        return openModemAtChannel(devicePath);
    });
}
