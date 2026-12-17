#!/system/bin/sh
# Bring up Intel XMM7480 (ice17) baseband on iPhone X GSM (d221) via iosm.ko.
# Requires /vendor/firmware/intel/xmm7480/{psi.img,ebl.img,SYS_SW.elf,LTEFW.elf,...}
# and per-device NVM/ticket files (bbticket_live.der or bbticket.der, *.nvm, *.der).
set -eu

FW_DIR="${1:-/vendor/firmware/intel/xmm7480}"
KO="${2:-/vendor/lib/modules/iosm.ko}"

if [ ! -f "$FW_DIR/psi.img" ] || [ ! -f "$FW_DIR/ebl.img" ]; then
    echo "loi-bb-boot: missing $FW_DIR/psi.img or ebl.img" >&2
    exit 1
fi

if [ -d /sys/module/iosm ]; then
    rmmod iosm || true
fi

OPTS="probe_personalization=1 probe_ticket=1 probe_ebl=1 probe_ebl_serve_sys_sw=1 probe_ebl_serve_radio=1 probe_apple_at_ring=1 probe_apple_ari=1"

if [ -f "$FW_DIR/dynamic.nvm" ] && [ -f "$FW_DIR/static.nvm" ]; then
    OPTS="$OPTS probe_ebl_serve_nvm=1"
fi
if [ -f "$FW_DIR/calib.nvm" ]; then
    OPTS="$OPTS probe_ebl_serve_calib=1"
fi
if [ -f "$FW_DIR/prov.der" ]; then
    OPTS="$OPTS probe_ebl_serve_prov=1"
fi
if [ -f "$FW_DIR/bbcfg.bin" ]; then
    OPTS="$OPTS probe_ebl_serve_bbcfg=1"
fi
if [ -f "$FW_DIR/bbpac.der" ]; then
    OPTS="$OPTS probe_ebl_serve_bbpac=1 probe_ebl_done_ack=1"
fi
if [ ! -f "$FW_DIR/bbticket.der" ]; then
    OPTS="$OPTS probe_ticket_wait=1"
fi

echo "loi-bb-boot: loading iosm ($OPTS)"
if [ -f "$KO" ]; then
    insmod "$KO" $OPTS
else
    modprobe iosm $OPTS
fi

echo "loi-bb-boot: waiting for /dev/wwan0at0 (or live 0xEE nonce in dmesg)..."
i=0
while [ "$i" -lt 60 ]; do
    if [ -c /dev/wwan0at0 ]; then
        chmod 0660 /dev/wwan* || true
        chown radio:radio /dev/wwan* || true
        echo "loi-bb-boot: modem ready at /dev/wwan0at0"
        setprop ctl.restart vendor.radio-apple-ice || true
        exit 0
    fi
    sleep 1
    i=$((i + 1))
done

echo "loi-bb-boot: /dev/wwan0at0 not up yet; inspect dmesg | grep iosm" >&2
exit 1
