# d221 audio smoke test

Run `tools/audio/test-loopback.sh TRANSPORT_ID` from this repo with the iPhone
X transport ID from `adb devices -l`. Use rooted ADB, JDK 11 or newer, Android
SDK platform 36 and build tools 36.0.0. The script checks the product before
playing anything. It uses the current volume. Disconnect headphones first.

The test asks Android to load system effects, starts the default Lineage
ringtone file through MediaPlayer, then loads the touch effect through
SoundPool. These Ogg files require the software Vorbis decoder. On d221,
`media.c2.hal.selection=aidl` makes the software Codec2 service discoverable.
Check `dumpsys media.player` for `c2.android.vorbis.decoder` after boot.

The second test plays two brief tones and measures the corresponding
frequencies with AudioRecord. No microphone recording is saved. The test
requires each tone to exceed its baseline and the other tone's response
by 20 dB on a common channel. This checks a signal path, not speech
quality, perceived loudness, or whether both physical speakers work.

## After switching Codec2 on a running phone

SystemUI loads Lock.ogg and Unlock.ogg once at startup. If the decoder was
missing then, fixing Codec2 leaves those sound IDs unusable. Run
`tools/audio/refresh-effects.sh TRANSPORT_ID` after the media services have
rediscovered Vorbis. It restarts SystemUI only if its log shows stale lock
sound IDs, then runs the effects-only test. The status bar may briefly
disappear. The vendor image selects AIDL before SystemUI starts, so this
is a one-time live repair, not a boot service.

Use `tools/audio/test-loopback.sh TRANSPORT_ID --effects` to test the
framework click, lock, unlock and touch samples without restarting SystemUI
or opening the microphone. This checks decoding and playback start, not
the physical lock-screen gesture or audibility.
