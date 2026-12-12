# loi-vendor-a11 — Android vendor layer for iPhone X (Apple A11 / T8015)

The shared `/vendor` configuration for LineageOS 24 / Android 17 GSIs on the iPhone X:
`d22` (iPhone10,3) and `d221` (iPhone10,6). The device tree (`loi-device-d22`) checks this
repository out at `vendor/apple/a11`.

Everything here starts from one file, [`bridges/subsystems.toml`](bridges/subsystems.toml). It
lists every subsystem with its Orchard feature states per board (copied from
`orchard/devices/<board>/device.toml`), kernel drivers, firmware files, sysfs evidence, fallback
and Android HAL status. A HAL is declared in VINTF only if it has an implementation we build.
`loi-vendor-pack validate` fails as soon as the registry, VINTF manifest, makefile, fstab or
init files disagree.

## Subsystems

Orchard states as of the catalog in this workspace (W = working, U = untested, M = missing).

| Bridge | Orchard features (d22 / d221) | Kernel | Android | Status |
| --- | --- | --- | --- | --- |
| display | display, screen_off, backlight: U / W | simpledrm, apple_dsi_bl | composer3 (drm_hwcomposer) + allocator (minigbm) + lights (`hal/lights`, brightness) | **advertised** |
| gpu | gpu_desktop: M / M | T8015 GPU driver, compute only (`apple/gfx-t8015.bin`) | ANGLE on SwiftShader (`vulkan.pastel`) | software |
| power-suspend | suspend, resume: U / W | s2idle (`apple/pmp-t8015.bin`) | power (AOSP example) + system_suspend | **advertised** |
| battery-health | battery U / W; charging, charging_control M | macsmc_power | health (AOSP example) | **advertised** |
| wifi | wifi: U / W | brcmfmac (`brcm/brcmfmac4357-pcie.apple,hercules{e,k}.*`) | wifi + wpa_supplicant | **advertised** |
| bluetooth | bluetooth_audio W / W, bluetooth_input U / U | hci_uart BCM (`brcm/BCM.apple,<board>.hcd`) | bluetooth (default) | **advertised** |
| sensors-imu | accelerometer, gyroscope W / W; light_sensor M | AOP IIO (`apple/aop-t8015*.bin`) | sensors | planned (no IIO-backed HAL packaged) |
| touch-buttons | touch U / W, buttons W / W | apple_hidspi_ts, macsmc-input | evdev to InputFlinger | kernel only |
| audio-mic | audio_output, audio_input: M / M | none | audio.core | planned |
| camera-isp | camera: M / M | no H10ISP driver | camera.provider | planned |
| haptics | no Orchard feature | AOP SPUApp and speaker PCM | IVibrator v4 in the audio service ([patch 0007](patches/0007-audio-taptic-vibrator.patch)) | **advertised** (d221: Android vibration felt on hardware) |
| cellular-gnss | cellular: M / M | no baseband transport | gnss, radio | planned |
| video-codec | video_decode_hevc: M / M | none | media.c2 (software Codec2 from the GSI) | planned |

"Planned" HALs are `hal.status = "withheld"` in the registry, with the reason, and are kept out
of [`etc/vintf/manifest.xml`](etc/vintf/manifest.xml).

## Files

| File | Installed as | Role |
| --- | --- | --- |
| `apple-a11-vendor.mk` | (inherited by the device tree) | `PRODUCT_PACKAGES` for every advertised/software bridge, `PRODUCT_COPY_FILES` for the files below, firmware |
| `etc/vintf/manifest.xml` | via `DEVICE_MANIFEST_FILE` | Device manifest: the seven advertised AIDL HALs |
| `hal/lights/` | `/vendor/bin/hw/android.hardware.lights-service.apple` | Rust lights HAL: one BACKLIGHT light that writes the panel's `apple-dsi-bl` brightness. Android falls back to it when the composer doesn't control brightness. `backlight.rs` is also built and tested by `cargo test` |
| `etc/fstab.apple_a11` | ramdisk `/fstab.apple_a11` and `/vendor/etc/fstab.apple_a11` | `loi_system` → `/system` (erofs or ext4), `loi_vendor` → `/vendor`, `loi_userdata` → `/data`, zram swap. `loi_boot` and APFS are never mounted |
| `etc/init/init.apple_a11.rc` | `/vendor/etc/init/` | firmware path, gralloc/hwc/EGL props, s2idle + system_suspend tuning, suspend kill switch |
| `etc/ueventd.apple_a11.rc` | `/vendor/etc/ueventd.rc` | `firmware_directories /vendor/firmware/` and DRM/input/IIO node permissions |

Device tree usage:

```make
# device.mk
$(call inherit-product, vendor/apple/a11/apple-a11-vendor.mk)
# BoardConfig.mk
DEVICE_MANIFEST_FILE := vendor/apple/a11/etc/vintf/manifest.xml
```

First-stage init finds the fstab through `androidboot.hardware=apple_a11`. `/dev/block/by-name/`
links exist only for the disk named in `androidboot.boot_devices`, so the kernel command line
needs both.

## Firmware

Firmware is never committed. `loi ipsw prepare` in loi-cli builds the verified Orchard bundle:
`<bundle>/vendor/firmware/{brcm,apple}/...`, using Orchard's Linux filenames, plus
`<bundle>/firmware-manifest.toml`. `/vendor/firmware` has the same layout as Orchard's
`lib/firmware`, and init points `firmware_class.path` at it. You can install it in either of
two ways:

- copy `<bundle>/vendor/firmware/*` to `vendor/apple/a11/firmware/` before the Android build
  (the makefile installs it when `firmware/brcm` or `firmware/apple` exists), or
- run `loi-vendor-pack stage --firmware-bundle <bundle>` after the build. The stage command
  checks the manifest's board and blob paths and warns about registry firmware the bundle
  doesn't have.

## Suspend

Orchard has s2idle suspend and resume working on d221. d22 is untested, and neither board has
been tried on Android yet. On the Android side:

- init writes `s2idle` to `/sys/power/mem_sleep`, so AOSP `system_suspend` autosleeps through
  `/sys/power/wakeup_count` and `/sys/power/state`.
- `suspend.*` properties turn on backoff, so a bad resume doesn't spin.
- `setprop persist.vendor.apple_a11.suspend 0` holds a kernel wakelock and keeps the phone awake
  (the kernel needs `CONFIG_PM_WAKELOCKS`). Set it back to `1` to release the wakelock.

## loi-vendor-pack

```sh
cargo run -- validate                       # registry vs VINTF vs makefile vs fstab vs init/ueventd
cargo run -- validate --orchard ../orchard  # also compare feature states and firmware recipes
cargo run -- stage --output out/vendor --firmware-bundle ../loi-cli/out/d221-firmware
cargo run -- probe                          # on the phone: read-only driver/node report
cargo run -- probe --sysroot fixture/ --board d221   # against a copied sysfs tree
```

`probe` reads only. It reports each registry sysfs path; DRM cards and render nodes; ALSA cards;
video4linux; IIO devices (with names); input devices with force feedback; wakeup sources;
`/sys/power` (state, s2idle, wakeup_count, wake_lock); and, when the board is known from the
devicetree or `--board`, each expected firmware file under `/vendor/firmware`.

CI runs `cargo fmt -- --check`, `cargo test --locked` and
`cargo clippy --all-targets --locked -- -D warnings`.

## SELinux policy

`sepolicy/vendor/` holds the vendor policy. `BoardConfigVendor.mk` adds it with
`BOARD_VENDOR_SEPOLICY_DIRS`, and the device tree includes that file.

- **`file_contexts`:**
  - the three `loi_*` partitions (with a new `vendor_block_device` type, since AOSP has none);
  - `/dev/dri`, which AOSP leaves unlabelled;
  - the composer, allocator, health, lights and power services that AOSP's generic policy doesn't label;
  - the same-process gralloc, ANGLE and SwiftShader libraries.
- **`genfs_contexts`:** the battery, USB controller and backlight sysfs paths, derived from `t8015.dtsi`. The backlight is `sysfs_leds`, which AOSP's lights policy may already write.
- **Allow rules:** the composer and allocator get DRM and dma-buf heap access; health gets the battery.

`tools/check-sepolicy.sh <system/sepolicy> [checkpolicy]` compiles the policy the way the Android build does, against `android-17.0.0_r2`. It needs AOSP's `checkpolicy`, which knows Android-only policy capabilities. The script fails on any undefined type, syntax error or neverallow violation. `.github/workflows/sepolicy.yml` builds AOSP's `checkpolicy` and runs the script on every policy change.

Before switching to enforcing, run `loi-vendor-pack probe --genfs` on a booted phone. It prints `genfscon` lines for the real `power_supply`, `udc`, `backlight` and `wakeup` paths of that boot, to compare with `genfs_contexts`.

`validate` also checks:

- every fstab partition and every shipped HAL service is labelled;
- init sets no `ro.*` properties (those live in `PRODUCT_VENDOR_PROPERTIES`);
- init creates the USB gadget, mounts adbd's FunctionFS and sets `sys.usb.controller=230100000.usbdev`.
