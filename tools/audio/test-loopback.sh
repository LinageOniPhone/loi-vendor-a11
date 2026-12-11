#!/usr/bin/env bash
# Supply the d221 ADB transport ID. No volume changes or persisted recordings.
set -euo pipefail
adb_cmd=(adb -t "${1:?supply d221 transport ID from adb devices -l}")
[[ "$("${adb_cmd[@]}" shell getprop ro.product.device)" == d221 ]] || exit 1
sdk=${ANDROID_HOME:-$HOME/Android/Sdk}
jar="$sdk/platforms/android-36/android.jar"
case ${2:-all} in
    --effects) tests="timeout 12 app_process /system/bin SystemSounds --effects" ;;
    all) tests="timeout 12 app_process /system/bin SystemSounds && timeout 12 app_process /system/bin AudioLoopback" ;;
    *) echo "Expected --effects or all" >&2; exit 2 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
javac --release 11 -cp "$jar" -d "$tmp" "$(dirname "$0")"/*.java
"$sdk/build-tools/36.0.0/d8" --lib "$jar" --output "$tmp/check.jar" "$tmp"/*.class
remote=/data/local/tmp/loi-loopback-$$.jar
"${adb_cmd[@]}" push "$tmp/check.jar" "$remote"
"${adb_cmd[@]}" shell "trap 'rm -f $remote' EXIT; export CLASSPATH=$remote; $tests"
