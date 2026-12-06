# Apple A11 (iPhone X d22/d221) vendor layer. Inherit from the device tree:
#   $(call inherit-product, vendor/apple/a11/apple-a11-vendor.mk)
# and keep `DEVICE_MANIFEST_FILE := vendor/apple/a11/etc/vintf/manifest.xml` in BoardConfig
# (the VINTF manifest is assembled by the build, not copied, so it is not listed below).
# `loi-vendor-pack validate` checks this file against bridges/subsystems.toml.

LOI_A11_VENDOR_PATH := vendor/apple/a11

# HAL services and fallbacks: exactly the `packages` of bridges with hal.status
# advertised (in the VINTF manifest) or software.
PRODUCT_PACKAGES += \
    android.hardware.bluetooth-service.default \
    android.hardware.composer.hwc3-service.drm \
    android.hardware.graphics.allocator-service.minigbm \
    android.hardware.health-service.example \
    android.hardware.power-service.example \
    android.hardware.wifi-service \
    libEGL_angle \
    libGLESv1_CM_angle \
    libGLESv2_angle \
    mapper.minigbm \
    vulkan.pastel \
    wpa_supplicant \
    wpa_supplicant.conf

# First-stage init reads the ramdisk fstab before /vendor is mounted; second-stage init and
# ueventd read the vendor copies.
PRODUCT_COPY_FILES += \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_RAMDISK)/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_VENDOR)/etc/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/init/init.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/init/init.apple_a11.rc \
    $(LOI_A11_VENDOR_PATH)/etc/ueventd.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/ueventd.rc

# Private firmware is never committed. Stage the verified Orchard bundle from loi-cli
# (`loi ipsw prepare`, which writes <bundle>/vendor/firmware/{brcm,apple}/...) into
# vendor/apple/a11/firmware/ before building, or overlay it afterwards with
# `loi-vendor-pack stage --firmware-bundle <bundle>`.
LOI_A11_FIRMWARE_DIR ?= $(LOI_A11_VENDOR_PATH)/firmware
ifneq ($(wildcard $(LOI_A11_FIRMWARE_DIR)/brcm $(LOI_A11_FIRMWARE_DIR)/apple),)
PRODUCT_COPY_FILES += \
    $(call find-copy-subdir-files,*,$(LOI_A11_FIRMWARE_DIR),$(TARGET_COPY_OUT_VENDOR)/firmware)
endif
