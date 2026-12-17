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
    android.hardware.radio-service.apple-ice \
    android.hardware.security.keymint-service \
    android.hardware.sensors-service.multihal \
    android.hardware.sensors@2.1-impl.apple-aop \
    android.hardware.thermal-service.linaro-generic \
    android.hardware.wifi-service \
    com.android.hardware.audio \
    com.android.hardware.gatekeeper.nonsecure \
    libEGL_angle \
    libGLESv1_CM_angle \
    libGLESv2_angle \
    loi-kexec-stage \
    mapper.minigbm \
    mesa3d \
    vulkan.pastel \
    wpa_supplicant

# First-stage init reads the ramdisk fstab before /vendor is mounted; second-stage init and
# ueventd read the vendor copies.
PRODUCT_COPY_FILES += \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_RAMDISK)/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/fstab.apple_a11:$(TARGET_COPY_OUT_VENDOR)/etc/fstab.apple_a11 \
    $(LOI_A11_VENDOR_PATH)/etc/init/init.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/init/init.apple_a11.rc \
    $(LOI_A11_VENDOR_PATH)/etc/init/wpa_supplicant.rc:$(TARGET_COPY_OUT_VENDOR)/etc/init/wpa_supplicant.rc \
    $(LOI_A11_VENDOR_PATH)/etc/ueventd.apple_a11.rc:$(TARGET_COPY_OUT_VENDOR)/etc/ueventd.rc \
    $(LOI_A11_VENDOR_PATH)/etc/thermal/thermal.json:$(TARGET_COPY_OUT_VENDOR)/etc/thermal.json \
    $(LOI_A11_VENDOR_PATH)/hal/sensors/hals.conf:$(TARGET_COPY_OUT_VENDOR)/etc/sensors/hals.conf \
    $(LOI_A11_VENDOR_PATH)/etc/wifi/wpa_supplicant_overlay.conf:$(TARGET_COPY_OUT_VENDOR)/etc/wifi/wpa_supplicant_overlay.conf \
    external/wpa_supplicant_8/wpa_supplicant/wpa_supplicant_template.conf:$(TARGET_COPY_OUT_VENDOR)/etc/wifi/wpa_supplicant.conf \
    hardware/interfaces/audio/aidl/default/audio_effects_config.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_effects_config.xml \
    frameworks/av/services/audiopolicy/config/audio_policy_volumes.xml:$(TARGET_COPY_OUT_VENDOR)/etc/audio_policy_volumes.xml \
    frameworks/av/services/audiopolicy/config/default_volume_tables.xml:$(TARGET_COPY_OUT_VENDOR)/etc/default_volume_tables.xml \
    frameworks/av/services/audiopolicy/config/r_submix_audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/r_submix_audio_policy_configuration.xml \
    frameworks/av/services/audiopolicy/config/bluetooth_with_le_audio_policy_configuration_7_0.xml:$(TARGET_COPY_OUT_VENDOR)/etc/bluetooth_with_le_audio_policy_configuration_7_0.xml \
    $(LOI_A11_VENDOR_PATH)/etc/primary_audio_policy_configuration.xml:$(TARGET_COPY_OUT_VENDOR)/etc/primary_audio_policy_configuration.xml \
    $(LOI_A11_VENDOR_PATH)/tools/cellular/loi-bb-boot.sh:$(TARGET_COPY_OUT_VENDOR)/bin/loi-bb-boot.sh \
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
#
# Display / HWC (Ported from martepato/x-droid 0003-snowcastle-Optional-DRM-display):
# - vendor.hwc.drm.device=/dev/dri/card% with patches/0005-drm_hwcomposer-skip-missing-card-nodes.patch
#   discovers both simpledrm (/dev/dri/card0) and apple-h10p (/dev/dri/card1 after apple-h10p
#   retires simpledrm's card0, or card0 when simpledrm is disabled), skipping non-KMS GPU cards.
# - drm_hwcomposer enables overlay planes by default (ro.vendor.hwc.use_overlay_planes=1), so
#   apple-h10p's GenPipe 1 overlay plane is used automatically when apple-h10p is active.
# - ro.vendor.hwc.drm.present_fence_not_reliable=true and
#   debug.sf.vsync_reactor_ignore_present_fences=true stay enabled for simpledrm compatibility
#   and remain safe on apple-h10p (whose swap-tag IRQ can complete up to one frame after vblank;
#   set both to false only when testing strict hardware present-fence pacing on apple-h10p).
ifeq ($(LOI_A11_GPU),asahi)
PRODUCT_VENDOR_PROPERTIES += ro.opengles.version=196610
else
PRODUCT_VENDOR_PROPERTIES += ro.opengles.version=196608
endif

PRODUCT_VENDOR_PROPERTIES += \
    wifi.interface=wlan0 \
    ro.hardware.hwcomposer=drm \
    ro.vendor.hwc.drm.present_fence_not_reliable=true \
    vendor.hwc.drm.device=/dev/dri/card% \
    ro.hardware.gralloc=minigbm \
    ro.hardware.egl=mesa \
    ro.hardware.vulkan=pastel \
    ro.cpuvulkan.version=4206592 \
    debug.hwui.renderer=skiagl \
    debug.renderengine.backend=skiaglthreaded \
    service.sf.prime_shader_cache=0 \
    ro.surface_flinger.supports_background_blur=0 \
    ro.sf.blurs_are_expensive=1 \
    ro.launcher.blur.appLaunch=0 \
    persist.sys.sf.disable_blurs=1 \
    debug.renderengine.blur_algorithm=none \
    ro.surface_flinger.enable_layer_caching=true \
    ro.egl.blobcache.multifile=true \
    ro.egl.blobcache.multifile_limit=134217728 \
    ro.surface_flinger.use_color_management=false \
    ro.surface_flinger.has_wide_color_display=false \
    ro.surface_flinger.has_HDR_display=false \
    ro.surface_flinger.protected_contents=false \
    ro.surface_flinger.use_content_detection_for_refresh_rate=false \
    ro.surface_flinger.max_frame_buffer_acquired_buffers=3 \
    ro.surface_flinger.enable_frame_rate_override=false \
    debug.sf.vsync_reactor_ignore_present_fences=true \
    debug.sf.enable_hwc_vds=0 \
    debug.sf.disable_backpressure=1 \
    debug.sf.latch_unsignaled=1 \
    debug.angle.feature_overrides_enabled=mapUnspecifiedColorSpaceToPassThrough \
    debug.angle.feature_overrides_disabled=exposeES32ForTesting \
    debug.hwui.render_dirty_regions=true \
    debug.hwui.use_buffer_age=true \
    ro.lmk.use_psi=true \
    ro.config.low_ram=false \
    dalvik.vm.heapstartsize=8m \
    dalvik.vm.heapgrowthlimit=256m \
    dalvik.vm.heapsize=512m \
    dalvik.vm.heaptargetutilization=0.75 \
    dalvik.vm.heapminfree=512k \
    dalvik.vm.heapmaxfree=8m \
    suspend.short_suspend_threshold_millis=2000 \
    suspend.max_sleep_time_millis=60000 \
    suspend.base_sleep_time_millis=100 \
    suspend.backoff_multiplier=2 \
    suspend.failed_suspend_backoff_enabled=true \
    suspend.short_suspend_backoff_enabled=true

# d221 boots the iPhone X ASoC card. Keep the stub on untested d22.
ifeq ($(TARGET_PRODUCT),lineage_d221)
PRODUCT_VENDOR_PROPERTIES += ro.boot.audio.tinyalsa.ignore_output=false
else
PRODUCT_VENDOR_PROPERTIES += ro.boot.audio.tinyalsa.ignore_output=true
endif

# The swcodec APEX registers IComponentStore/software over AIDL. HIDL
# discovery leaves only in-process AAC, so SoundPool cannot decode Ogg.
PRODUCT_VENDOR_PROPERTIES += \
    media.c2.hal.selection=aidl \
    vendor.loi.radio.at_device=/dev/wwan0at0 \
    vendor.loi.radio.data_iface=wwan% \
    ro.telephony.default_network=9,9 \
    telephony.lteOnCdmaDevice=0 \
    ro.radio.noril=no
