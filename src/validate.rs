//! Cross-checks: registry ⇄ VINTF ⇄ vendor makefile ⇄ fstab ⇄ init/ueventd (⇄ Orchard).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::registry::{BOARDS, FEATURE_STATES, HalStatus, Registry, SCHEMA};
use crate::vendor::{
    self, BOARD_PATH, FSTAB_PATH, INIT_PATH, MAKEFILE_PATH, Makefile, Partition, SEPOLICY_DIR,
    TREE_PATH, UEVENTD_PATH, VINTF_PATH,
};

/// Partition labels written by loi-cli's planner, with the mount point Android uses.
pub const FSTAB_LABELS: [(&str, &str); 3] = [
    ("loi_system", "/system"),
    ("loi_vendor", "/vendor"),
    ("loi_userdata", "/data"),
];
/// The Orchard XBOOTLDR partition; Android must never mount it.
pub const BOOT_LABEL: &str = "loi_boot";
pub const FIRMWARE_DIR: &str = "/vendor/firmware";
/// HAL services that system/sepolicy/vendor/file_contexts already labels (android-17.0.0_r2).
pub const AOSP_LABELLED_SERVICES: [&str; 6] = [
    "android.hardware.bluetooth-service.default",
    "android.hardware.health-service.example",
    "android.hardware.power-service.example",
    "android.hardware.security.keymint-service",
    "android.hardware.sensors-service.multihal",
    "android.hardware.wifi-service",
];
/// HAL services labelled by external BOARD_VENDOR_SEPOLICY_DIRS packages
/// (hardware/linaro/libpm/sepolicy/thermal/file_contexts).
pub const EXTERNAL_LABELLED_SERVICES: [&str; 1] =
    ["android.hardware.thermal-service.linaro-generic"];
/// Advertised AIDL HALs whose packages already install VINTF fragments under
/// /vendor/etc/vintf/manifest/ (duplicating them in etc/vintf/manifest.xml fails checkvintf).
pub const AOSP_VINTF_FRAGMENT_HALS: [&str; 8] = [
    "android.hardware.bluetooth",
    "android.hardware.graphics.allocator",
    "android.hardware.graphics.composer3",
    "android.hardware.health",
    "android.hardware.power",
    "android.hardware.sensors",
    "android.hardware.thermal",
    "android.hardware.wifi",
];
/// Files outside this tree that apple-a11-vendor.mk may copy: AOSP sources in
/// every LineageOS 24 checkout, for config that Android 17 ships as a file, not a module.
pub const AOSP_COPY_SOURCES: [&str; 7] = [
    "external/wpa_supplicant_8/wpa_supplicant/wpa_supplicant_template.conf",
    "hardware/interfaces/audio/aidl/default/audio_effects_config.xml",
    "frameworks/av/services/audiopolicy/config/audio_policy_volumes.xml",
    "frameworks/av/services/audiopolicy/config/default_volume_tables.xml",
    "frameworks/av/services/audiopolicy/config/r_submix_audio_policy_configuration.xml",
    "frameworks/av/services/audiopolicy/config/bluetooth_with_le_audio_policy_configuration_7_0.xml",
    "device/google/cuttlefish/shared/config/audio/policy/audio_policy_configuration.xml",
];
/// UDC of the T8015 dwc2 gadget controller (t8015.dtsi usbdev@230100000).
pub const USB_CONTROLLER: &str = "230100000.usbdev";

#[derive(Debug)]
pub struct Summary {
    pub bridges: usize,
    pub advertised: Vec<String>,
    pub withheld: Vec<String>,
    pub packages: usize,
    pub orchard_checked: bool,
}

fn read(root: &Path, rel: &str) -> Result<String> {
    let path = root.join(rel);
    fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
}

/// Run every check; `Err` only for unreadable/unparsable input, problems are collected.
pub fn problems(root: &Path, orchard: Option<&Path>) -> Result<(Registry, Vec<String>)> {
    let reg = Registry::load(root)?;
    let mut p = Vec::new();
    check_registry(&reg, &mut p);
    let manifests = read(root, VINTF_PATH)?
        + &read(root, "etc/vintf/taptic.xml")?
        + &read(root, "hal/radio/android.hardware.radio-service.apple-ice.xml")?;
    check_vintf(&reg, &manifests, &mut p);
    check_makefile(
        root,
        &reg,
        &Makefile::parse(&read(root, MAKEFILE_PATH)?),
        &mut p,
    );
    check_fstab(&read(root, FSTAB_PATH)?, &mut p);
    check_init(&read(root, INIT_PATH)?, &read(root, UEVENTD_PATH)?, &mut p);
    check_board(&read(root, BOARD_PATH)?, &mut p);
    check_sepolicy(
        &reg,
        &read(root, &format!("{SEPOLICY_DIR}/file_contexts"))?,
        &read(root, &format!("{SEPOLICY_DIR}/genfs_contexts"))?,
        &mut p,
    );
    if let Some(orchard) = orchard {
        check_orchard(&reg, orchard, &mut p)?;
    }
    Ok((reg, p))
}

pub fn validate(root: &Path, orchard: Option<&Path>) -> Result<Summary> {
    let (reg, problems) = problems(root, orchard)?;
    if !problems.is_empty() {
        bail!(
            "{} problem(s) in {}:\n  - {}",
            problems.len(),
            root.display(),
            problems.join("\n  - ")
        );
    }
    let to_vec = |s: BTreeSet<&str>| s.into_iter().map(str::to_owned).collect();
    Ok(Summary {
        bridges: reg.bridge.len(),
        advertised: to_vec(reg.advertised_hals()),
        withheld: to_vec(reg.withheld_hals()),
        packages: reg.packages().len(),
        orchard_checked: orchard.is_some(),
    })
}

fn check_registry(reg: &Registry, p: &mut Vec<String>) {
    if reg.schema != SCHEMA {
        p.push(format!(
            "registry schema {} (expected {SCHEMA})",
            reg.schema
        ));
    }
    let mut names = BTreeSet::new();
    for b in &reg.bridge {
        let n = &b.name;
        if !names.insert(n.as_str()) {
            p.push(format!("{n}: duplicate bridge name"));
        }
        if b.fallback.trim().is_empty() {
            p.push(format!("{n}: empty fallback"));
        }
        // Orchard states: one table per board, keyed exactly by orchard_features.
        let wanted: BTreeSet<&str> = b.orchard_features.iter().map(String::as_str).collect();
        for board in b.orchard.keys() {
            if !BOARDS.contains(&board.as_str()) {
                p.push(format!("{n}: unknown board {board} in [bridge.orchard]"));
            }
        }
        for board in b.board_firmware.keys() {
            if !BOARDS.contains(&board.as_str()) {
                p.push(format!(
                    "{n}: unknown board {board} in [bridge.board_firmware]"
                ));
            }
        }
        if !wanted.is_empty() {
            for board in BOARDS {
                let states = b.orchard.get(board);
                let have: BTreeSet<&str> = states
                    .map(|s| s.keys().map(String::as_str).collect())
                    .unwrap_or_default();
                if have != wanted {
                    p.push(format!(
                        "{n}: [bridge.orchard.{board}] has {have:?}, orchard_features lists {wanted:?}"
                    ));
                }
                for (feature, state) in states.into_iter().flatten() {
                    if !FEATURE_STATES.contains(&state.as_str()) {
                        p.push(format!(
                            "{n}: {board}.{feature} = {state:?} is not an Orchard state"
                        ));
                    }
                }
            }
        }
        for fw in BOARDS.iter().flat_map(|board| b.firmware_for(board)) {
            if !(fw.starts_with("apple/") || fw.starts_with("brcm/"))
                || fw.contains("..")
                || fw.starts_with('/')
            {
                p.push(format!(
                    "{n}: firmware {fw:?} must be relative to {FIRMWARE_DIR} under apple/ or brcm/"
                ));
            }
        }
        check_hal(b, p);
    }
}

fn check_hal(b: &crate::registry::Bridge, p: &mut Vec<String>) {
    let (n, hal) = (&b.name, &b.hal);
    let reason = hal.reason.as_deref().unwrap_or("").trim();
    let mut need = |ok: bool, what: &str| {
        if !ok {
            p.push(format!("{n}: hal.status = {} {what}", hal.status.as_str()));
        }
    };
    match hal.status {
        HalStatus::Advertised => {
            need(!hal.aidl.is_empty(), "needs aidl entries");
            need(!hal.packages.is_empty(), "needs implementing packages");
            need(
                !b.kernel_drivers.is_empty(),
                "needs the kernel drivers it relies on",
            );
            need(
                b.has_linux_driver(),
                "needs an Orchard feature that is working or untested on some board",
            );
        }
        HalStatus::Software => {
            need(hal.aidl.is_empty(), "must not list aidl HALs");
            need(!hal.packages.is_empty(), "needs fallback packages");
        }
        HalStatus::KernelOnly => {
            need(
                hal.aidl.is_empty() && hal.packages.is_empty(),
                "takes no aidl or packages",
            );
        }
        HalStatus::Withheld => {
            need(!hal.aidl.is_empty(), "must name the planned aidl HAL");
            need(hal.packages.is_empty(), "must not ship packages");
            need(!reason.is_empty(), "needs a reason");
        }
    }
}

fn check_vintf(reg: &Registry, xml: &str, p: &mut Vec<String>) {
    let hals = vendor::vintf_hals(xml);
    let mut declared = BTreeSet::new();
    for h in &hals {
        if h.format != "aidl" {
            p.push(format!(
                "VINTF: {} uses format {:?}; only AIDL HALs ship",
                h.name, h.format
            ));
        }
        if !declared.insert(h.name.as_str()) {
            p.push(format!("VINTF: {} declared twice", h.name));
        }
    }
    let advertised = reg.advertised_hals();
    for name in &declared {
        if AOSP_VINTF_FRAGMENT_HALS.contains(name) {
            p.push(format!(
                "VINTF declares {name}, which is already provided by its AOSP package's vintf_fragment"
            ));
        } else if !advertised.contains(name) {
            let why = if reg.withheld_hals().contains(name) {
                "withheld in the registry (no implementation)"
            } else {
                "not advertised by any bridge"
            };
            p.push(format!("VINTF declares {name}, which is {why}"));
        }
    }
    for name in &advertised {
        if !AOSP_VINTF_FRAGMENT_HALS.contains(name) && !declared.contains(name) {
            p.push(format!("VINTF is missing advertised HAL {name}"));
        }
    }
}

fn check_makefile(root: &Path, reg: &Registry, mk: &Makefile, p: &mut Vec<String>) {
    let built: Vec<String> = mk.list("PRODUCT_PACKAGES");
    let built_set: BTreeSet<&str> = built.iter().map(String::as_str).collect();
    let wanted = reg.packages();
    for pkg in wanted.difference(&built_set) {
        p.push(format!(
            "{MAKEFILE_PATH}: PRODUCT_PACKAGES is missing {pkg}"
        ));
    }
    for pkg in built_set.difference(&wanted) {
        p.push(format!(
            "{MAKEFILE_PATH}: PRODUCT_PACKAGES has {pkg}, which no bridge ships"
        ));
    }
    let mut dests = BTreeMap::new();
    for (src, dst) in mk.copy_files() {
        match src.strip_prefix(&format!("{TREE_PATH}/")) {
            Some(rel) if root.join(rel).is_file() => {}
            Some(rel) => p.push(format!("{MAKEFILE_PATH}: copies missing file {rel}")),
            None if AOSP_COPY_SOURCES.contains(&src.as_str()) => {}
            None => p.push(format!(
                "{MAKEFILE_PATH}: copy source {src} is outside {TREE_PATH}"
            )),
        }
        if rel_of(&src) == Some(VINTF_PATH) {
            p.push(format!(
                "{MAKEFILE_PATH}: VINTF goes through DEVICE_MANIFEST_FILE, not PRODUCT_COPY_FILES"
            ));
        }
        if dests.insert(dst.clone(), src).is_some() {
            p.push(format!("{MAKEFILE_PATH}: two copies install {dst}"));
        }
    }
    let installs = |src: &str, part: Partition| {
        dests
            .iter()
            .any(|(dst, s)| rel_of(s) == Some(src) && vendor::partition_of(dst) == part)
    };
    for (src, part) in [
        (FSTAB_PATH, Partition::Ramdisk("fstab.apple_a11")),
        (FSTAB_PATH, Partition::Vendor("etc/fstab.apple_a11")),
        (INIT_PATH, Partition::Vendor("etc/init/init.apple_a11.rc")),
        (UEVENTD_PATH, Partition::Vendor("etc/ueventd.rc")),
    ] {
        if !installs(src, part) {
            p.push(format!("{MAKEFILE_PATH}: must install {src} to {part:?}"));
        }
    }
    if !mk.mentions("$(TARGET_COPY_OUT_VENDOR)/firmware") {
        p.push(format!(
            "{MAKEFILE_PATH}: firmware is never installed to {FIRMWARE_DIR}"
        ));
    }
}

fn rel_of(src: &str) -> Option<&str> {
    src.strip_prefix(TREE_PATH)?.strip_prefix('/')
}

fn check_fstab(text: &str, p: &mut Vec<String>) {
    let entries = match vendor::parse_fstab(text) {
        Ok(e) => e,
        Err(e) => return p.push(format!("{FSTAB_PATH}: {e}")),
    };
    for (label, mount) in FSTAB_LABELS {
        let matching: Vec<_> = entries.iter().filter(|e| e.mount_point == mount).collect();
        if matching.is_empty() {
            p.push(format!("{FSTAB_PATH}: no {mount} entry"));
        }
        for e in &matching {
            if e.label() != Some(label) {
                p.push(format!(
                    "{FSTAB_PATH}: {mount} must come from by-name/{label}, not {}",
                    e.source
                ));
            }
            if mount != "/data" && !e.has_flag("first_stage_mount") {
                p.push(format!("{FSTAB_PATH}: {mount} needs first_stage_mount"));
            }
        }
    }
    for e in &entries {
        if e.fs_type.eq_ignore_ascii_case("apfs") {
            p.push(format!(
                "{FSTAB_PATH}: APFS must never be mounted ({})",
                e.source
            ));
        }
        match e.label() {
            Some(BOOT_LABEL) => p.push(format!("{FSTAB_PATH}: {BOOT_LABEL} belongs to Orchard")),
            Some(l) if !FSTAB_LABELS.iter().any(|(x, _)| *x == l) => {
                p.push(format!("{FSTAB_PATH}: unknown partition label {l}"))
            }
            _ => {}
        }
    }
}

fn check_init(init: &str, ueventd: &str, p: &mut Vec<String>) {
    for (needle, why) in [
        ("/vendor/etc/fstab.apple_a11", "mount_all the shared fstab"),
        (
            FIRMWARE_DIR,
            "point firmware_class.path at /vendor/firmware",
        ),
        (
            "/sys/power/mem_sleep s2idle",
            "select s2idle (the only T8015 sleep state)",
        ),
        (
            "mount functionfs adb /dev/usb-ffs/adb",
            "mount adbd's FunctionFS",
        ),
    ] {
        if !init.contains(needle) {
            p.push(format!("{INIT_PATH}: must {why}"));
        }
    }
    if !init.contains(&format!("setprop sys.usb.controller {USB_CONTROLLER}")) {
        p.push(format!(
            "{INIT_PATH}: must set sys.usb.controller to {USB_CONTROLLER}"
        ));
    }
    for line in init.lines().map(str::trim) {
        if let Some(prop) = line.strip_prefix("setprop ro.") {
            p.push(format!(
                "{INIT_PATH}: vendor_init cannot set ro.{prop}; use PRODUCT_VENDOR_PROPERTIES"
            ));
        }
    }
    if !ueventd
        .lines()
        .any(|l| l.trim().starts_with("firmware_directories") && l.contains(FIRMWARE_DIR))
    {
        p.push(format!(
            "{UEVENTD_PATH}: firmware_directories must include {FIRMWARE_DIR}/"
        ));
    }
}

/// Board settings: the VINTF manifest and vendor sepolicy must come from this tree.
fn check_board(text: &str, p: &mut Vec<String>) {
    for needle in [
        format!("LOI_A11_VENDOR_PATH := {TREE_PATH}"),
        format!("DEVICE_MANIFEST_FILE := $(LOI_A11_VENDOR_PATH)/{VINTF_PATH}"),
        "DEVICE_MANIFEST_FILE += $(LOI_A11_VENDOR_PATH)/etc/vintf/taptic.xml".to_owned(),
        "BOARD_VENDOR_SEPOLICY_DIRS += $(LOI_A11_VENDOR_PATH)/sepolicy/d221".to_owned(),
        format!("BOARD_VENDOR_SEPOLICY_DIRS += $(LOI_A11_VENDOR_PATH)/{SEPOLICY_DIR}"),
        "BOARD_VENDOR_SEPOLICY_DIRS += hardware/linaro/libpm/sepolicy/thermal".to_owned(),
    ] {
        if !text.lines().any(|l| l.trim() == needle) {
            p.push(format!("{BOARD_PATH}: missing `{needle}`"));
        }
    }
}

/// Labels every fstab partition and every HAL service binary this tree ships.
fn check_sepolicy(reg: &Registry, file_contexts: &str, genfs: &str, p: &mut Vec<String>) {
    let fc = format!("{SEPOLICY_DIR}/file_contexts");
    let mut paths = BTreeSet::new();
    for line in file_contexts.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let ctx = fields.last().copied().unwrap_or_default();
        if !(2..=3).contains(&fields.len()) || !ctx.starts_with("u:object_r:") {
            p.push(format!("{fc}: malformed line `{line}`"));
            continue;
        }
        if !paths.insert(fields[0].replace('\\', "")) {
            p.push(format!("{fc}: {} is labelled twice", fields[0]));
        }
    }
    for (label, _) in FSTAB_LABELS {
        if !paths.contains(&format!("/dev/block/by-name/{label}")) {
            p.push(format!("{fc}: no label for /dev/block/by-name/{label}"));
        }
    }
    for pkg in reg.packages() {
        let service = pkg.starts_with("android.hardware.") && pkg.contains("-service");
        if !service {
            continue;
        }
        let suffix = format!("/bin/hw/{pkg}");
        let labelled_here = paths.iter().any(|path| path.ends_with(&suffix));
        if AOSP_LABELLED_SERVICES.contains(&pkg) {
            if labelled_here {
                p.push(format!(
                    "{fc}: HAL service {pkg} is already labelled by AOSP system/sepolicy/vendor/file_contexts"
                ));
            }
        } else if EXTERNAL_LABELLED_SERVICES.contains(&pkg) {
            if labelled_here {
                p.push(format!(
                    "{fc}: HAL service {pkg} is already labelled by its external BOARD_VENDOR_SEPOLICY_DIRS policy"
                ));
            }
        } else if !labelled_here {
            p.push(format!("{fc}: HAL service {pkg} has no exec label"));
        }
    }
    for line in genfs.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() != 4 || fields[0] != "genfscon" || !fields[2].starts_with('/') {
            p.push(format!(
                "{SEPOLICY_DIR}/genfs_contexts: malformed line `{line}`"
            ));
        }
    }
}

#[derive(Deserialize)]
struct Recipe {
    outputs: Vec<RecipeOutput>,
}

#[derive(Deserialize)]
struct RecipeOutput {
    destination: String,
}

/// Compare against an Orchard checkout: feature vocabulary, per-board feature states and
/// firmware recipe outputs (Orchard installs to lib/firmware, Android to /vendor/firmware).
fn check_orchard(reg: &Registry, orchard: &Path, p: &mut Vec<String>) -> Result<()> {
    let vocab: toml::Table = toml::from_str(&read(orchard, "features.toml")?)?;
    for board in BOARDS {
        let device: toml::Table =
            toml::from_str(&read(orchard, &format!("devices/{board}/device.toml"))?)?;
        let features = device
            .get("features")
            .and_then(toml::Value::as_table)
            .with_context(|| format!("orchard devices/{board}/device.toml has no [features]"))?;
        let recipe: Recipe =
            serde_json::from_str(&read(orchard, &format!("devices/{board}/firmware.json"))?)
                .with_context(|| format!("parsing orchard devices/{board}/firmware.json"))?;
        let outputs: BTreeSet<&str> = recipe
            .outputs
            .iter()
            .filter_map(|o| o.destination.strip_prefix("lib/firmware/"))
            .collect();
        for b in &reg.bridge {
            for feature in &b.orchard_features {
                if !vocab.contains_key(feature) {
                    p.push(format!(
                        "{}: {feature} is not in orchard/features.toml",
                        b.name
                    ));
                }
                let ours = b.orchard.get(board).and_then(|s| s.get(feature));
                let theirs = features.get(feature).and_then(toml::Value::as_str);
                if ours.map(String::as_str) != theirs {
                    p.push(format!(
                        "{}: {board}.{feature} is {ours:?} here but {theirs:?} in Orchard",
                        b.name
                    ));
                }
            }
            for fw in b.firmware_for(board) {
                if !outputs.contains(fw) {
                    p.push(format!(
                        "{}: {board} firmware {fw} is not an output of Orchard's recipe",
                        b.name
                    ));
                }
            }
        }
    }
    Ok(())
}
