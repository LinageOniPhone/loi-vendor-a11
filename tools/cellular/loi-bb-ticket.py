#!/usr/bin/env python3
"""Fetch a live Apple TSS Baseband Ticket (bbticket_live.der) for iPhone X d221 (ICE17).

Usage:
  loi-bb-ticket.py --build-manifest BuildManifest.plist \
      --serial <24-hex-chars> --nonce <40-hex-chars> \
      --ecid <hex-or-dec> -o bbticket_live.der

Reads the modem's live 12-byte serial and 20-byte nonce printed by iosm
("probe: live serial ... nonce ..."), builds a TSS request against Apple's
signed iOS 16.7.16 (20H392) BuildManifest for iPhone10,6 (d221ap, ICE17
chip 0x65, BbGoldCertId 524245983), posts it over IPv4 to
https://gs.apple.com/TSS/controller?action=2, and writes the returned
BBTicket DER blob.
"""
import argparse
import plistlib
import subprocess
import sys

DEFAULT_GOLD_CERT_IDS = {
    "d221ap": 524245983,  # iPhone10,6 (iPhone X GSM, Intel XMM7480 / ICE17)
    "d201ap": 524245983,  # iPhone10,4 (iPhone 8 GSM, ICE17)
    "d211ap": 524245983,  # iPhone10,5 (iPhone 8 Plus GSM, ICE17)
}


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--build-manifest", required=True, help="Path to IPSW BuildManifest.plist")
    ap.add_argument("--serial", required=True, help="12-byte hex BbSNUM from iosm 0xEE log")
    ap.add_argument("--nonce", required=True, help="20-byte hex BbNonce from iosm 0xEE log")
    ap.add_argument("--ecid", default="0", help="Device ECID (0x... or decimal, optional for BBTicket)")
    ap.add_argument("--board-config", default="d221ap", help="BoardConfig (default: d221ap)")
    ap.add_argument("--gold-cert-id", type=lambda s: int(s, 0), default=None,
                    help="Override BbGoldCertId (default: 524245983 for d221ap)")
    ap.add_argument("-o", "--output", required=True, help="Output DER path (bbticket_live.der)")
    args = ap.parse_args()

    snum = bytes.fromhex(args.serial.replace(" ", "").replace(":", ""))
    nonce = bytes.fromhex(args.nonce.replace(" ", "").replace(":", ""))
    ecid = int(args.ecid, 0)
    if len(snum) != 12:
        sys.exit(f"Expected 12-byte BbSNUM, got {len(snum)} bytes")
    if len(nonce) != 20:
        sys.exit(f"Expected 20-byte BbNonce, got {len(nonce)} bytes")

    with open(args.build_manifest, "rb") as f:
        bm = plistlib.load(f)

    bc_lower = args.board_config.lower()
    ident = None
    for bi in bm.get("BuildIdentities", []):
        info = bi.get("Info", {})
        if info.get("DeviceClass", "").lower() == bc_lower and info.get("RestoreBehavior") == "Erase":
            ident = bi
            break
    if ident is None:
        for bi in bm.get("BuildIdentities", []):
            if bi.get("Info", {}).get("DeviceClass", "").lower() == bc_lower:
                ident = bi
                break
    if ident is None:
        sys.exit(f"No BuildIdentity found for {args.board_config}")

    bb_chip_id = ident.get("BbChipID", 0x65)
    if isinstance(bb_chip_id, str):
        bb_chip_id = int(bb_chip_id, 0)

    gold_cert = args.gold_cert_id
    if gold_cert is None:
        raw_gc = ident.get("BbGoldCertId")
        if isinstance(raw_gc, str):
            gold_cert = int(raw_gc, 0)
        elif isinstance(raw_gc, int):
            gold_cert = raw_gc
        else:
            gold_cert = DEFAULT_GOLD_CERT_IDS.get(bc_lower, 0)
    if not gold_cert:
        sys.exit(f"Missing BbGoldCertId for {args.board_config}; pass --gold-cert-id")

    req_dict = {
        "@BBTicket": True,
        "@HostPlatformInfo": "linux",
        "@VersionInfo": "libauthinstall-1000.0.1",
        "BbChipID": bb_chip_id,
        "BbGoldCertId": gold_cert,
        "BbNonce": nonce,
        "BbSNUM": snum,
    }
    if ecid:
        req_dict["ApECID"] = ecid

    for k in (
        "BbSkeyId",
        "BbActivationManifestKeyHash",
        "BbCalibrationManifestKeyHash",
        "BbFactoryActivationManifestKeyHash",
        "BbFDRSecurityKeyHash",
        "BbProvisioningManifestKeyHash",
    ):
        if k in ident and ident[k]:
            req_dict[k] = ident[k]

    manifest = ident.get("Manifest", {})
    bfw = manifest.get("BasebandFirmware")
    if not isinstance(bfw, dict):
        sys.exit("BuildIdentity Manifest missing BasebandFirmware dictionary")
    req_bfw = {k: v for k, v in bfw.items() if k != "Info"}
    if not req_bfw:
        sys.exit("BasebandFirmware dictionary has no digest entries")
    req_dict["BasebandFirmware"] = req_bfw

    # Include any additional Bb* manifest entries if present.
    for k, v in manifest.items():
        if k.startswith("Bb") and isinstance(v, dict):
            entry = {fk: fv for fk, fv in v.items() if fk != "Info"}
            if entry:
                req_dict[k] = entry

    body = plistlib.dumps(req_dict, fmt=plistlib.FMT_XML)
    proc = subprocess.run(
        [
            "curl",
            "-4sS",
            "--max-time",
            "30",
            "-X",
            "POST",
            "-H",
            "Content-Type: text/xml; charset=utf-8",
            "-H",
            "User-Agent: InetURL/1.0",
            "-H",
            "Cache-Control: no-cache",
            "--data-binary",
            "@-",
            "http://gs.apple.com/TSS/controller?action=2",
        ],
        input=body,
        capture_output=True,
    )
    if proc.returncode != 0:
        sys.exit(f"curl to Apple TSS failed: {proc.stderr.decode('utf-8', 'replace')}")
    raw = proc.stdout.decode("utf-8", "replace")

    if "STATUS=0&" not in raw:
        sys.exit(f"Apple TSS rejected request: {raw[:400]}")

    plist_start = raw.find("<?xml")
    if plist_start < 0:
        sys.exit("Apple TSS response missing XML plist")
    tss = plistlib.loads(raw[plist_start:].encode("utf-8"))
    ticket = tss.get("BBTicket")
    if not ticket:
        sys.exit(f"Apple TSS response missing BBTicket (keys: {list(tss.keys())})")

    with open(args.output, "wb") as f:
        f.write(ticket)
    print(f"Wrote {len(ticket)} bytes to {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
