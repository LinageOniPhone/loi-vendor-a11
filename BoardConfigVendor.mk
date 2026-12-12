# Apple A11 (iPhone X d22/d221) board settings owned by the vendor layer.
# Include from the device tree's BoardConfig:
#   include vendor/apple/a11/BoardConfigVendor.mk
# `loi-vendor-pack validate` checks this file; tools/check-sepolicy.sh compiles
# sepolicy/vendor against AOSP's platform policy.

LOI_A11_VENDOR_PATH := vendor/apple/a11

DEVICE_MANIFEST_FILE := $(LOI_A11_VENDOR_PATH)/etc/vintf/manifest.xml
ifeq ($(TARGET_PRODUCT),lineage_d221)
DEVICE_MANIFEST_FILE += $(LOI_A11_VENDOR_PATH)/etc/vintf/taptic.xml
BOARD_VENDOR_SEPOLICY_DIRS += $(LOI_A11_VENDOR_PATH)/sepolicy/d221
endif
BOARD_VENDOR_SEPOLICY_DIRS += $(LOI_A11_VENDOR_PATH)/sepolicy/vendor
BOARD_VENDOR_SEPOLICY_DIRS += hardware/linaro/libpm/sepolicy/thermal
BOARD_WLAN_DEVICE := emulator
WPA_SUPPLICANT_VERSION := VER_0_8_X

# Default A11 GPU stack: x-droid Mesa Gallium OpenGL ES 3.0 on powervr-t8015.ko.
# `loi build` syncs external/mesa to the matching source revision.
# Override with `LOI_A11_GPU=asahi` to build the alternate Orchard/Asahi stack.
LOI_A11_GPU ?= xdroid
BOARD_MESA3D_USES_MESON_BUILD := true
ifeq ($(LOI_A11_GPU),asahi)
BOARD_MESA3D_GALLIUM_DRIVERS := asahi
BOARD_MESA3D_MESON_ARGS := -Dmesa-clc=system -Dprecomp-compiler=system
else
BOARD_MESA3D_GALLIUM_DRIVERS := xdroid
BOARD_MESA3D_VULKAN_DRIVERS :=
BOARD_MESA3D_MESON_ARGS :=
endif
