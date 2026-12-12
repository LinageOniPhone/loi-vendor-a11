#!/bin/sh
# Compile sepolicy/vendor together with AOSP's platform policy the way the
# Android build assembles policy.conf (system/sepolicy/build/soong/policy.go),
# then run checkpolicy, which also enforces every neverallow. Finally check
# that each type used in file_contexts / genfs_contexts is declared.
#
#   tools/check-sepolicy.sh <system/sepolicy checkout> [checkpolicy]
#
# CI clones system/sepolicy at the tag in AOSP_SEPOLICY_TAG below.
set -eu
AOSP_SEPOLICY_TAG=android-17.0.0_r2
# Vendor API level of an Android 17 vendor image (YYYYMM of the release).
BOARD_API_LEVEL=202604

[ $# -ge 1 ] || { echo "usage: $0 <system/sepolicy> [checkpolicy] (tag $AOSP_SEPOLICY_TAG)" >&2; exit 2; }
aosp=$1
checkpolicy=${2:-checkpolicy}
here=$(cd "$(dirname "$0")/.." && pwd)
ours=$here/sepolicy/vendor
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

dirs="$aosp/flagging $aosp/public $aosp/private $aosp/vendor $ours $here/sepolicy/d221"
order="flagging_macros security_classes initial_sids access_vectors global_macros
neverallow_macros mls_macros mls_decl mls policy_capabilities te_macros ioctl_defines
ioctl_macros nlmsg_defines nlmsg_macros TE roles_decl roles users initial_sid_contexts
fs_use genfs_contexts port_contexts"

: >"$work/files"
for name in $order; do
  for dir in $dirs; do
    if [ "$name" = TE ]; then
      for f in "$dir/attributes" "$dir"/*.te; do [ -f "$f" ] && echo "$f"; done
    else
      [ -f "$dir/$name" ] && echo "$dir/$name"
    fi
  done >>"$work/files"
done

# Release flags from flagging/Android.bp: on (as in the android-17 release, whose
# private policy uses flag-gated types unconditionally) unless in SEPOLICY_FLAGS_DISABLED.
flags=""
for f in $(sed -n '/flags: \[/,/\]/s/.*"\(RELEASE_[A-Z0-9_]*\)".*/\1/p' "$aosp/flagging/Android.bp"); do
  case " ${SEPOLICY_FLAGS_DISABLED:-} " in *" $f "*) v=false ;; *) v=true ;; esac
  flags="$flags -D target_flag_$f=$v"
done

# Defaults of a userdebug, full-Treble arm64 device without ASAN or coverage.
# shellcheck disable=SC2086
xargs m4 --fatal-warnings -s $flags \
  -D mls_num_sens=1 -D mls_num_cats=1024 -D target_arch=arm64 \
  -D target_with_asan=false -D target_with_dexpreopt=false \
  -D target_with_native_coverage=false -D target_build_variant=userdebug \
  -D is_cts=false -D target_full_treble=true -D target_compatible_property=true \
  -D target_treble_sysprop_neverallow=true -D target_enforce_sysprop_owner=true \
  -D target_exclude_build_test=false \
  -D target_requires_insecure_execmem_for_swiftshader=false \
  -D target_enforce_debugfs_restriction=true -D target_recovery=false \
  -D target_restricts_ashmem_usage=false -D target_board_api_level=$BOARD_API_LEVEL \
  <"$work/files" >"$work/policy.conf"

"$checkpolicy" -M -c 30 -o "$work/policy" "$work/policy.conf" >/dev/null
echo "policy compiles with $(basename "$aosp") ($(grep -c . "$work/files") source files), neverallows hold"

missing=0
for t in $(sed -n 's/.*u:object_r:\([a-z0-9_]*\):s0.*/\1/p' "$ours/file_contexts" "$ours/genfs_contexts" | sort -u); do
  grep -qE "^(type $t[,;]|typealias .* alias $t;)" "$work/policy.conf" || { echo "undeclared type: $t" >&2; missing=1; }
done
[ "$missing" -eq 0 ] && echo "every labelled type is declared"
exit "$missing"
