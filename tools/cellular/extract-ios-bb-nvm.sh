#!/bin/sh
# Read-only extractor for per-device iPhone X (d221 / ICE17) baseband NVM/cert
# blobs from a mounted iOS APFS Preboot / BasebandData directory.
# Never modifies iOS APFS volumes.
set -eu

SRC="${1:?usage: $0 <mounted-ios-preboot-or-bbdata-dir> <dest-xmm7480-dir>}"
DST="${2:?usage: $0 <mounted-ios-preboot-or-bbdata-dir> <dest-xmm7480-dir>}"
mkdir -p "$DST"

for f in dynamic.nvm static.nvm calib.nvm prov.der bbpac.der bbticket.der; do
    found=$(find "$SRC" -maxdepth 6 -type f -iname "$f" 2>/dev/null | head -n 1 || true)
    if [ -n "$found" ]; then
        cp -v "$found" "$DST/$f"
    else
        echo "missing (optional or encrypted on iOS): $f" >&2
    fi
done
