# loi-vendor-a11 — Project Treble Vendor Layer & HAL Bridges for iPhone X (Apple A11)

`loi-vendor-a11` provides the Project Treble `/vendor` partition tree, Android 17 VINTF manifest, `init`/`fstab`/`ueventd` scripts, subsystem HAL bridge specs, and Rust packager (`loi-vendor-pack`) that allow **generic ARM64 LineageOS 24 / Android 17 GSIs** to boot on the iPhone X (`d22`/`d221`).

## Subsystem Bridge Architecture (IPSW Firmware → Linux Kernel → Android AIDL HAL)

Private hardware firmware extracted from the latest iPhone X IPSW via `loi ipsw fetch/extract/bundle` (powered by [`blacktop/ipsw`](https://github.com/blacktop/ipsw)) is injected into `/vendor/firmware/` at bundle/install time—never committed to this repository.

| Subsystem | IPSW Firmware Directory | Linux Interface | Android 17 AIDL HAL |
| --- | --- | --- | --- |
| **GPU / Display** | `/vendor/firmware/apple/agx-g10` | DRM/KMS (`simpledrm` / future Apple G10 DRM) | `android.hardware.graphics.composer3` (`drm_hwcomposer`) + `minigbm` / Mesa or SwiftShader fallback |
| **CPU / Power** | `/vendor/firmware/apple/aop-pmp` | `cpufreq` / EAS + Apple SMC/AOP | `android.hardware.power` + `android.hardware.thermal` |
| **Wi-Fi** | `/vendor/firmware/brcm` | `brcmfmac` (`cfg80211`) | `android.hardware.wifi` + `wpa_supplicant` |
| **Bluetooth** | `/vendor/firmware/brcm` | `hci_bcm` (`btlinux`) | `android.hardware.bluetooth` |
| **Audio & Mic** | `/vendor/firmware/apple/audio` | ALSA / PipeWire + Calliope/SmartAmp | `android.hardware.audio.core` (TinyALSA bridge) |
| **Cameras** | `/vendor/firmware/apple/isp` | V4L2 / `libcamera` + H10ISP | `android.hardware.camera.provider` |
| **Haptics** | `/vendor/firmware/apple/haptics` | Linux `evdev` force-feedback (`ff-memless`) | `android.hardware.vibrator` |
| **GPS / GNSS** | `/vendor/firmware/apple/baseband-gnss` | Modem QMI/MBIM/NMEA serial bridge | `android.hardware.gnss` |
| **Touch & Sensors** | `/vendor/firmware/apple/touch` | Z2 SPI multitouch + IIO accel/gyro/ALS | `input/evdev` + `android.hardware.sensors` |
| **Video Codec** | `/vendor/firmware/apple/ave` | V4L2 stateless (`apple-vxd`/AVE) | `android.hardware.media.c2` |

## Usage

```sh
# Validate the vendor tree and subsystem bridge table
cargo test

# Stage /vendor tree (optionally merging a private IPSW firmware bundle from loi-cli)
cargo run -- stage --output ./out/vendor-stage --firmware-bundle ../loi-cli/out/firmware-bundle
```
