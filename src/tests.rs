//! Fixture tests over the real tree and mutated copies of it.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use crate::probe::Probe;
use crate::registry::{REGISTRY_PATH, Registry};
use crate::stage::stage;
use crate::validate::{problems, validate};
use crate::vendor::{BOARD_PATH, FSTAB_PATH, INIT_PATH, MAKEFILE_PATH, UEVENTD_PATH, VINTF_PATH};

const FILE_CONTEXTS: &str = "sepolicy/vendor/file_contexts";
const TREE_FILES: [&str; 14] = [
    REGISTRY_PATH,
    VINTF_PATH,
    "etc/vintf/taptic.xml",
    "hal/radio/android.hardware.radio-service.apple-ice.xml",
    MAKEFILE_PATH,
    FSTAB_PATH,
    INIT_PATH,
    "etc/init/wpa_supplicant.rc",
    "etc/thermal/thermal.json",
    "etc/wifi/wpa_supplicant_overlay.conf",
    UEVENTD_PATH,
    BOARD_PATH,
    FILE_CONTEXTS,
    "sepolicy/vendor/genfs_contexts",
];

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn write(path: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A copy of the vendor tree that a test may mutate.
fn tree_copy() -> TempDir {
    let tmp = tempfile::tempdir().unwrap();
    for rel in TREE_FILES {
        write(&tmp.path().join(rel), fs::read(repo().join(rel)).unwrap());
    }
    tmp
}

fn edit(root: &Path, rel: &str, from: &str, to: &str) {
    let path = root.join(rel);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(from), "{rel} lacks {from:?}");
    fs::write(&path, text.replacen(from, to, 1)).unwrap();
}

fn assert_problem(root: &Path, needle: &str) {
    let (_, p) = problems(root, None).unwrap();
    assert!(
        p.iter().any(|x| x.contains(needle)),
        "expected a problem containing {needle:?}, got {p:#?}"
    );
}

#[test]
fn shipped_tree_is_consistent() {
    let s = validate(repo(), None).unwrap();
    assert_eq!(
        s.advertised,
        [
            "android.hardware.bluetooth",
            "android.hardware.graphics.allocator",
            "android.hardware.graphics.composer3",
            "android.hardware.health",
            "android.hardware.light",
            "android.hardware.power",
            "android.hardware.radio.config",
            "android.hardware.radio.data",
            "android.hardware.radio.ims",
            "android.hardware.radio.ims.media",
            "android.hardware.radio.messaging",
            "android.hardware.radio.modem",
            "android.hardware.radio.network",
            "android.hardware.radio.sap",
            "android.hardware.radio.sim",
            "android.hardware.radio.voice",
            "android.hardware.sensors",
            "android.hardware.thermal",
            "android.hardware.vibrator",
            "android.hardware.wifi",
        ]
    );
    for planned in [
        "android.hardware.camera.provider",
        "android.hardware.gnss",
    ] {
        assert!(
            s.withheld.iter().any(|w| w == planned),
            "{planned} not planned"
        );
    }
}

#[test]
fn shipped_tree_matches_sibling_orchard_checkout() {
    let orchard = repo().join("../orchard");
    if !orchard.join("features.toml").is_file() {
        eprintln!("skipping: no Orchard checkout at {}", orchard.display());
        return;
    }
    validate(repo(), Some(&orchard)).unwrap();
}

#[test]
fn withheld_hal_in_vintf_is_rejected() {
    let t = tree_copy();
    edit(
        t.path(),
        VINTF_PATH,
        "</manifest>",
        "<hal format=\"aidl\"><name>android.hardware.gnss</name></hal></manifest>",
    );
    assert_problem(t.path(), "gnss, which is withheld");
    edit(
        t.path(),
        VINTF_PATH,
        "</manifest>",
        "<hal format=\"aidl\"><name>android.hardware.bluetooth</name></hal></manifest>",
    );
    assert_problem(
        t.path(),
        "android.hardware.bluetooth, which is already provided by its AOSP package's vintf_fragment",
    );
}

#[test]
fn missing_and_extra_packages_are_rejected() {
    let t = tree_copy();
    edit(
        t.path(),
        MAKEFILE_PATH,
        "    vulkan.pastel \\\n",
        "    android.hardware.vibrator-service.example \\\n",
    );
    assert_problem(t.path(), "PRODUCT_PACKAGES is missing vulkan.pastel");
    assert_problem(t.path(), "vibrator-service.example, which no bridge ships");
}

#[test]
fn advertising_without_a_driver_is_rejected() {
    let t = tree_copy();
    edit(
        t.path(),
        REGISTRY_PATH,
        r#"kernel_drivers = ["aop-spuapp", "t8020-speakers"]"#,
        "kernel_drivers = []",
    );
    assert_problem(
        t.path(),
        "haptics: hal.status = advertised needs the kernel drivers",
    );
}

#[test]
fn fstab_must_use_planner_labels() {
    let t = tree_copy();
    let fstab = t.path().join(FSTAB_PATH);
    let text = fs::read_to_string(&fstab).unwrap();
    let text: String = text
        .lines()
        .filter(|l| !l.contains(" /system "))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(
        &fstab,
        text + "/dev/block/by-name/loi_boot /boot vfat ro wait\n",
    )
    .unwrap();
    assert_problem(t.path(), "no /system entry");
    assert_problem(t.path(), "loi_boot belongs to Orchard");
}

#[test]
fn orchard_drift_is_reported() {
    let orchard = tempfile::tempdir().unwrap();
    let reg = Registry::load(repo()).unwrap();
    let mut vocab = String::new();
    for f in reg.bridge.iter().flat_map(|b| &b.orchard_features) {
        vocab += &format!("{f} = \"x\"\n");
    }
    write(&orchard.path().join("features.toml"), vocab);
    for board in ["d22", "d221"] {
        let mut device = String::from("[features]\n");
        for b in &reg.bridge {
            for (f, state) in b.orchard.get(board).into_iter().flatten() {
                device += &format!("{f} = \"{state}\"\n");
            }
        }
        if board == "d22" {
            device = device.replace("suspend = \"untested\"", "suspend = \"working\"");
        }
        write(
            &orchard.path().join(format!("devices/{board}/device.toml")),
            device,
        );
        let outputs: Vec<String> = reg
            .firmware_for(board)
            .filter(|fw| !fw.starts_with("apple/gfx"))
            .map(|fw| format!("{{\"destination\":\"lib/firmware/{fw}\"}}"))
            .collect();
        write(
            &orchard
                .path()
                .join(format!("devices/{board}/firmware.json")),
            format!("{{\"outputs\":[{}]}}", outputs.join(",")),
        );
    }
    let (_, p) = problems(repo(), Some(orchard.path())).unwrap();
    assert!(
        p.iter()
            .any(|x| x.contains("d22.suspend is Some(\"untested\") here but Some(\"working\")"))
    );
    assert!(
        p.iter()
            .any(|x| x.contains("d221 firmware apple/gfx-t8015.bin is not an output"))
    );
    assert_eq!(p.len(), 3, "{p:#?}");
}

fn bundle(board: &str, files: &[&str], listed: &[&str]) -> TempDir {
    let b = tempfile::tempdir().unwrap();
    for f in files {
        write(&b.path().join("vendor/firmware").join(f), b"blob");
    }
    let blobs: String = listed
        .iter()
        .map(|f| format!("[[blobs]]\nvendor_path = \"/vendor/firmware/{f}\"\nsha256 = \"00\"\n"))
        .collect();
    write(
        &b.path().join("firmware-manifest.toml"),
        format!("schema = 1\nboard_id = \"{board}\"\nprivate_only = true\n{blobs}"),
    );
    b
}

#[test]
fn stage_installs_vendor_paths_and_bundle() {
    let fw = "brcm/BCM.apple,d221.hcd";
    let b = bundle("d221", &[fw], &[fw]);
    let out = tempfile::tempdir().unwrap();
    let r = stage(repo(), out.path(), Some(b.path())).unwrap();
    for rel in [
        "etc/ueventd.rc",
        "etc/fstab.apple_a11",
        "etc/init/init.apple_a11.rc",
        "etc/init/wpa_supplicant.rc",
        "etc/primary_audio_policy_configuration.xml",
        "etc/sensors/hals.conf",
        "etc/thermal.json",
        "etc/wifi/wpa_supplicant_overlay.conf",
        "etc/vintf/manifest.xml",
        "bin/loi-bb-boot.sh",
        "firmware/brcm/BCM.apple,d221.hcd",
    ] {
        assert!(out.path().join(rel).is_file(), "{rel} not staged");
    }
    assert_eq!((r.config_files, r.firmware_files), (10, 1));
    assert_eq!(r.board.as_deref(), Some("d221"));
    assert!(
        r.missing_firmware
            .iter()
            .any(|f| f == "apple/gfx-t8015.bin")
    );
    assert!(!r.missing_firmware.iter().any(|f| f == fw));
}

#[test]
fn stage_rejects_foreign_or_incomplete_bundles() {
    let out = tempfile::tempdir().unwrap();
    let foreign = bundle("j42d", &["apple/x.bin"], &[]);
    assert!(stage(repo(), out.path(), Some(foreign.path())).is_err());
    let incomplete = bundle("d22", &["apple/pmp-t8015.bin"], &["apple/aop-t8015.bin"]);
    let err = stage(repo(), out.path(), Some(incomplete.path())).unwrap_err();
    assert!(err.to_string().contains("bundle lacks"), "{err}");
}

fn fake_sysroot() -> (TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let s = t.path().to_path_buf();
    write(
        &s.join("sys/firmware/devicetree/base/compatible"),
        b"apple,d221\0apple,t8015\0apple,arm-platform\0",
    );
    write(&s.join("sys/class/drm/card0/dev"), "226:0");
    write(&s.join("sys/class/drm/renderD128/dev"), "226:128");
    write(&s.join("sys/power/state"), "freeze mem");
    write(&s.join("sys/power/mem_sleep"), "[s2idle]");
    write(&s.join("sys/power/wakeup_count"), "7");
    write(&s.join("sys/class/wakeup/wakeup0/name"), "macsmc-input");
    write(
        &s.join("sys/bus/iio/devices/iio:device0/name"),
        "apple-aop-accel",
    );
    write(&s.join("sys/class/input/input0/capabilities/ff"), "0");
    write(
        &s.join("sys/class/input/input1/capabilities/ff"),
        "107030000 0",
    );
    write(&s.join("sys/class/input/input1/name"), "taptic");
    write(&s.join("vendor/firmware/apple/aop-t8015.bin"), "x");
    fs::create_dir_all(s.join("sys/class/video4linux")).unwrap();
    (t, s)
}

#[test]
fn probe_reports_nodes_from_a_sysfs_fixture() {
    let (_t, root) = fake_sysroot();
    let reg = Registry::load(repo()).unwrap();
    let probe = Probe::new(&root);
    assert_eq!(probe.board(), Some("d221"));
    let f = probe.run(&reg, probe.board());
    let get = |group: &str, item: &str| {
        f.iter()
            .find(|x| x.group == group && x.item == item)
            .unwrap_or_else(|| panic!("no finding {group}/{item}"))
    };
    assert!(get("display", "class/drm").present);
    assert!(!get("audio-mic", "class/sound").present);
    assert!(
        !get("camera-isp", "class/video4linux").present,
        "empty class dir"
    );
    assert!(get("nodes", "drm cards").present);
    assert!(!get("nodes", "alsa cards").present);
    assert!(!get("nodes", "video4linux").present);
    assert_eq!(get("nodes", "input force-feedback").detail, "input1=taptic");
    assert_eq!(
        get("nodes", "iio devices").detail,
        "iio:device0=apple-aop-accel"
    );
    assert!(get("power", "mem_sleep has s2idle").present);
    assert!(!get("power", "wake_lock").present);
    assert!(get("firmware", "apple/aop-t8015.bin").present);
    assert!(!get("firmware", "brcm/BCM.apple,d221.hcd").present);
    assert!(
        !f.iter().any(|x| x.item.contains("herculese")),
        "d22 firmware probed on d221"
    );
}

#[test]
fn sepolicy_must_label_partitions_and_services() {
    let t = tree_copy();
    edit(
        t.path(),
        FILE_CONTEXTS,
        "/dev/block/by-name/loi_vendor",
        "/dev/block/by-name/other",
    );
    assert_problem(t.path(), "no label for /dev/block/by-name/loi_vendor");
    edit(
        t.path(),
        FILE_CONTEXTS,
        r"android\.hardware\.lights-service\.apple",
        "something-else",
    );
    assert_problem(
        t.path(),
        "android.hardware.lights-service.apple has no exec label",
    );
    let mut fc = fs::read_to_string(t.path().join(FILE_CONTEXTS)).unwrap();
    fc.push_str(
        "\n/(vendor|system/vendor)/bin/hw/android\\.hardware\\.power-service\\.example u:object_r:hal_power_default_exec:s0\n",
    );
    fc.push_str(
        "/vendor/bin/hw/android\\.hardware\\.thermal-service\\.linaro-generic u:object_r:hal_thermal_linaro_exec:s0\n",
    );
    fs::write(t.path().join(FILE_CONTEXTS), fc).unwrap();
    assert_problem(
        t.path(),
        "android.hardware.power-service.example is already labelled by AOSP",
    );
    assert_problem(
        t.path(),
        "android.hardware.thermal-service.linaro-generic is already labelled by its external",
    );
}

#[test]
fn board_config_must_add_vendor_sepolicy() {
    let t = tree_copy();
    edit(
        t.path(),
        BOARD_PATH,
        "BOARD_VENDOR_SEPOLICY_DIRS",
        "# BOARD_VENDOR_SEPOLICY_DIRS",
    );
    assert_problem(t.path(), "BOARD_VENDOR_SEPOLICY_DIRS");
}

#[test]
fn init_must_not_set_read_only_props_and_must_configure_usb() {
    let t = tree_copy();
    edit(
        t.path(),
        INIT_PATH,
        "on init\n",
        "on init\n    setprop ro.hardware.egl angle\n",
    );
    assert_problem(t.path(), "vendor_init cannot set ro.hardware.egl");
    edit(
        t.path(),
        INIT_PATH,
        "setprop sys.usb.controller",
        "setprop sys.usb.other",
    );
    assert_problem(t.path(), "sys.usb.controller");
}

#[cfg(unix)]
#[test]
fn genfs_resolves_class_links_to_device_paths() {
    let t = tempfile::tempdir().unwrap();
    let dev = t
        .path()
        .join("sys/devices/platform/soc/236000100.smc/macsmc-power/power_supply/macsmc-battery");
    fs::create_dir_all(&dev).unwrap();
    fs::create_dir_all(t.path().join("sys/class/power_supply")).unwrap();
    std::os::unix::fs::symlink(&dev, t.path().join("sys/class/power_supply/macsmc-battery"))
        .unwrap();
    assert_eq!(
        Probe::new(t.path()).genfs(),
        [
            "genfscon sysfs /devices/platform/soc/236000100.smc/macsmc-power/power_supply/macsmc-battery  u:object_r:sysfs_batteryinfo:s0"
        ]
    );
}

#[test]
fn backlight_levels_follow_luminance_and_reach_the_device() {
    use crate::backlight::{Backlight, SYSFS_BACKLIGHT, level};
    // The HAL reads the class directory the display bridge declares.
    let reg = Registry::load(repo()).unwrap();
    assert!(reg.bridge.iter().any(|b| {
        b.sysfs
            .iter()
            .any(|s| format!("/sys/{s}") == SYSFS_BACKLIGHT)
    }));
    assert_eq!(level(0xff00_0000u32 as i32, 2047), 0); // black: off
    assert_eq!(level(0xffff_ffffu32 as i32, 2047), 2047); // white: max
    assert_eq!(level(0xff01_0101u32 as i32, 2047), 8); // dim, never off
    assert_eq!(level(0xff02_0202u32 as i32, 2047), 16);
    assert_eq!(level(0xff80_8080u32 as i32, 2047), 1028);

    let tmp = TempDir::new().unwrap();
    assert!(Backlight::find(tmp.path()).is_err());
    let dev = tmp.path().join("218400000.backlight");
    fs::create_dir(&dev).unwrap();
    fs::write(dev.join("max_brightness"), "2047\n").unwrap();
    let bl = Backlight::find(tmp.path()).unwrap();
    assert_eq!(bl.name(), "218400000.backlight");
    assert_eq!(bl.set_color(0xffff_ffffu32 as i32).unwrap(), 2047);
    assert_eq!(fs::read_to_string(dev.join("brightness")).unwrap(), "2047");
}
