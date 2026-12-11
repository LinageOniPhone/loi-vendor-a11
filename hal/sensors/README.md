# Apple AOP sensors

The AOSP AIDL Sensors Multi-HAL loads the Apple AOP sub-HAL using
`/vendor/etc/sensors/hals.conf`. The sub-HAL enumerates the Orchard
`apple-aop-accel`, `apple-aop-gyro`, `apple-aop-compass` and
`apple-aop-pressure` devices by kernel name. It uses each device's binary
IIO buffer and CLOCK_BOOTTIME timestamps. It accepts Android sampling periods
within the drivers' 1–100 Hz range and uses kernel-provided scales.

The A11 accelerometer reports gravity with the opposite sign from Android's
proper acceleration. With the phone stationary and screen-up, verify about
+9.81 m/s² on Z. With the phone upright in portrait, verify about +9.81 m/s²
on Y. Check that a counterclockwise turn about the screen produces positive
gyroscope Z. Compass readings report unreliable accuracy pending on-device
calibration and axis validation. The barometer reports hPa.

After boot, inspect `adb shell dumpsys sensorservice` for the four sensors,
then exercise auto-rotation and log the sample values in each orientation.
Check that no IIO buffer remains enabled after its final Android client
unregisters, and check timestamps after suspend/resume. The CT721 light
sensor and VL62L0 proximity sensor appear in the d221 firmware boot messages.
The iPhone XS CT721 driver reads raw channels by taking over its I²C master
with the AOP stopped. On the iPhone X the AOP stays active for the motion
sensors, and Android needs calibrated lux. The light and proximity sensors
have no bound IIO device in this build and are omitted from the Android list.
