#!/usr/bin/env bash
# Run once on d221 after enabling Codec2 live. Fresh boots need no restart.
set -euo pipefail
transport=${1:?supply the iPhone X transport ID from adb devices -l}
phone=(adb -t "$transport" shell)
[[ "$("${phone[@]}" getprop ro.product.device)" == d221 ]]
[[ "$("${phone[@]}" id -u)" == 0 ]]
[[ "$("${phone[@]}" getprop media.c2.hal.selection)" == aidl ]]
codecs=$("${phone[@]}" dumpsys media.player)
[[ "$codecs" == *c2.android.vorbis.decoder* ]] || {
    echo 'Vorbis unavailable. Fix Codec2 discovery before reloading sound effects.' >&2
    exit 1
}
# SystemUI keeps failed sound IDs for its lifetime. Only recycle a process
# whose own log shows stale IDs. Leave an already healthy UI alone.
pid=$("${phone[@]}" pidof com.android.systemui)
[[ "$pid" =~ ^[0-9]+$ ]]
log=$("${phone[@]}" logcat -d --pid="$pid" -s SoundPool:W)
if grep -Eq 'play soundID (1|2) not READY' <<<"$log"; then
    "${phone[@]}" "test \"\$(pidof com.android.systemui)\" = $pid && kill -TERM $pid"
    for _ in {1..20}; do
        sleep 0.5
        new=$("${phone[@]}" pidof com.android.systemui || true)
        if [[ "$new" =~ ^[0-9]+$ && "$new" != "$pid" ]]; then break; fi
    done
    [[ -n "$new" && "$new" != "$pid" ]] || exit 1
fi
exec "$(dirname "$0")/test-loopback.sh" "$transport" --effects
