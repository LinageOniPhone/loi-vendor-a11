#!/bin/sh
# Exercise the production mixer and worker against an in-memory PCM.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
src=${1:-"$here/../../../lineage/hardware/interfaces/audio/aidl/default/alsa"}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/android-base" "$tmp/tinyalsa"
printf '#define GUARDED_BY(x)\n#define REQUIRES(x)\n#define NO_THREAD_SAFETY_ANALYSIS\n' > "$tmp/android-base/thread_annotations.h"
printf '#include <iostream>\n#define LOG(x) std::cerr\n' > "$tmp/android-base/logging.h"
cp "$here/fake.h" "$tmp/tinyalsa/asoundlib.h"
"${CXX:-c++}" -std=c++20 -Wall -Wextra -Werror -pthread -I"$tmp" -I"$src" "$src/Haptics.cpp" "$here/test.cpp" -o "$tmp/test"
"$tmp/test"
