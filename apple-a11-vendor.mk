# Apple A11 (iPhone X d22/d221) vendor layer. Inherit from the device tree:
#   $(call inherit-product, vendor/apple/a11/apple-a11-vendor.mk)
# Board settings (DEVICE_MANIFEST_FILE, BOARD_VENDOR_SEPOLICY_DIRS) live in
# BoardConfigVendor.mk; the VINTF manifest is assembled by the build, not copied.
# `loi-vendor-pack validate` checks this file against bridges/subsystems.toml.

LOI_A11_VENDOR_PATH := vendor/apple/a11

# HAL services and fallbacks: exactly the `packages` of bridges with hal.status
# advertised (in the VINTF manifest) or software.
PRODUCT_PACKAGES += \
    android.hardware.bluetooth-service.default \
    android.hardware.composer.hwc3-service.drm \
    android.hardware.graphics.allocator-service.minigbm \
    android.hardware.health-service.example \
    android.hardware.lights-service.apple \
    android.hardware.power-service.example \
    android.hardware.security.keymint-service \
    android.hardware.wifi-service \
    com.android.hardware.audio \
    com.android.hardware.gatekeeper.nonsecure \
    libEGL_angle \
    libGLESv1_CM_angle \
    libGLESv2_angle \
    mapper.minigbm \
    vulkan.pastel \
    wpa_supplicant

# First-stage init reads the ramdisk fstab before /vendor is mounted; second-stage init and
# ueventd read the vendor copies.
PRODUCT_COPY_FILES += \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_RAMDISK)/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_VENDOR)/etc/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/init/init.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/init/init.apple_a11.rc \
    $(LOI_A11_VENDOR_PATH)/etc/ueventd.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/ueventd.rc \
    external/wpa_supplicant_8/wpa_supplicant/wpa_supplicant_template.conf:$(TARGET_COPY_OUT_VENDOR)/etc/wifi/wpa_supplicant.conf \
    hardware/interfaces/audio/aidl/default/audio_effects_config.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_effects_config.xml \
    frameworks/av/services/audiopolicy/config/audio_policy_volumes.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_policy_volumes.xml \
    frameworks/av/services/audiopolicy/config/default_volume_tables.xml:$(TARGET_COPY_OUT_VENDOR)/etc/default_volume_tables.xml \
    frameworks/av/services/audiopolicy/config/r_submix_audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/r_submix_audio_policy_configuration.xml \
    frameworks/av/services/audiopolicy/config/bluetooth_with_le_audio_policy_configuration_7_0.xml:$(TARGET_COPY_OUT_VENDOR)/etc/bluetooth_with_le_audio_policy_configuration_7_0.xml \
    device/google/cuttlefish/shared/config/audio/policy/primary_audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/primary_audio_policy_configuration.xml \
    device/google/cuttlefish/shared/config/audio/policy/audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_policy_configuration.xml

# Private firmware is never committed. Stage the verified Orchard bundle from loi-cli
# (`loi ipsw prepare`, which writes <bundle>/vendor/firmware/{brcm,apple}/...) into
# vendor/apple/a11/firmware/ before building, or overlay it afterwards with
# `loi-vendor-pack stage --firmware-bundle <bundle>`.
LOI_A11_FIRMWARE_DIR ?= $(LOI_A11_VENDOR_PATH)/firmware
ifneq ($(wildcard $(LOI_A11_FIRMWARE_DIR)/brcm $(LOI_A11_FIRMWARE_DIR)/apple),)
PRODUCT_COPY_FILES += \
    $(call find-copy-subdir-files,*,$(LOI_A11_FIRMWARE_DIR),$(TARGET_COPY_OUT_VENDOR)/firmware)
endif

# Vendor properties. Kept here rather than in init: vendor_init may not set ro.* or
# the suspend daemon's properties.
PRODUCT_VENDOR_PROPERTIES += \
    ro.hardware.hwcomposer=drm \
    ro.hardware.gralloc=minigbm \
    ro.hardware.egl=angle \
    ro.hardware.vulkan=pastel \
    debug.hwui.renderer=skiagl \
    ro.lmk.use_psi=true \
    ro.config.low_ram=false \
    suspend.short_suspend_threshold_millis=2000 \
    suspend.max_sleep_time_millis=60000 \
    suspend.base_sleep_time_millis=100 \
    suspend.backoff_multiplier=2 \
    suspend.failed_suspend_backoff_enabled=true \
    suspend.short_suspend_backoff_enabled=true
