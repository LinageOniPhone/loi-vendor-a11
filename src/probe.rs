//! Read-only hardware probe: which registry drivers/nodes exist on this device.
//! Everything is read under `root` (`/` on a phone, a fixture directory in tests).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::registry::{BOARDS, Registry};

#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub group: String,
    pub item: String,
    pub present: bool,
    pub detail: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.present { "yes" } else { "no " };
        write!(f, "  [{mark}] {:<28} {}", self.item, self.detail)
    }
}

/// sysfs class -> SELinux type that the vendor policy should give its devices.
const GENFS_CLASSES: [(&str, &str); 4] = [
    ("power_supply", "sysfs_batteryinfo"),
    ("udc", "sysfs_udc"),
    ("backlight", "sysfs_leds"),
    ("wakeup", "sysfs_wakeup"),
];

pub struct Probe {
    root: PathBuf,
}

impl Probe {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel.trim_start_matches('/'))
    }

    fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.path(rel))
            .ok()
            .map(|s| s.trim().to_owned())
    }

    /// Sorted entry names of a directory whose name starts with `prefix`.
    fn entries(&self, rel: &str, prefix: &str) -> Option<Vec<String>> {
        let mut names: Vec<String> = fs::read_dir(self.path(rel))
            .ok()?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with(prefix))
            .collect();
        names.sort();
        Some(names)
    }

    /// `genfscon` lines for the sysfs classes the vendor policy labels, resolved
    /// through the class symlinks to the real `/sys/devices/...` paths of this boot.
    pub fn genfs(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (class, ty) in GENFS_CLASSES {
            for name in self
                .entries(&format!("sys/class/{class}"), "")
                .unwrap_or_default()
            {
                let Ok(real) = fs::canonicalize(self.path(&format!("sys/class/{class}/{name}")))
                else {
                    continue;
                };
                let Ok(rel) = real.strip_prefix(self.path("sys")) else {
                    continue;
                };
                let rel = format!("/{}", rel.display());
                // Class devices under /devices/virtual already have AOSP labels.
                if !rel.starts_with("/devices/virtual/") {
                    lines.push(format!("genfscon sysfs {rel}  u:object_r:{ty}:s0"));
                }
            }
        }
        lines
    }

    /// Board from the devicetree `compatible` list ("apple,d221\0apple,t8015\0...").
    pub fn board(&self) -> Option<&'static str> {
        let compat = fs::read(self.path("sys/firmware/devicetree/base/compatible")).ok()?;
        let compat = String::from_utf8_lossy(&compat);
        let entries: Vec<&str> = compat.split('\0').collect();
        BOARDS
            .into_iter()
            .find(|b| entries.contains(&format!("apple,{b}").as_str()))
    }

    pub fn run(&self, reg: &Registry, board: Option<&str>) -> Vec<Finding> {
        let mut out = Vec::new();
        for b in &reg.bridge {
            for rel in &b.sysfs {
                out.push(self.sysfs_node(&b.name, rel));
            }
        }
        self.nodes(&mut out);
        self.power(&mut out);
        if let Some(board) = board {
            for fw in reg.firmware_for(board) {
                let present = self.path("vendor/firmware").join(fw).is_file();
                out.push(finding(
                    "firmware",
                    fw,
                    present,
                    if present { "" } else { "missing" },
                ));
            }
        }
        out
    }

    /// A registry sysfs path counts as present if it is a file or a non-empty directory.
    fn sysfs_node(&self, bridge: &str, rel: &str) -> Finding {
        let path = format!("sys/{rel}");
        let (present, detail) = match self.entries(&path, "") {
            Some(names) => (!names.is_empty(), summarize(&names)),
            None => match self.read(&path) {
                Some(text) => (true, text),
                None => (false, "absent".to_owned()),
            },
        };
        finding(bridge, rel, present, &detail)
    }

    /// Device classes the planned HALs would bind to.
    fn nodes(&self, out: &mut Vec<Finding>) {
        for (item, dir, prefix) in [
            ("drm cards", "sys/class/drm", "card"),
            ("drm render nodes", "sys/class/drm", "renderD"),
            ("alsa cards", "sys/class/sound", "card"),
            ("video4linux", "sys/class/video4linux", "video"),
            ("wakeup sources", "sys/class/wakeup", "wakeup"),
        ] {
            let names = self.entries(dir, prefix).unwrap_or_default();
            let detail = summarize(&names);
            out.push(finding("nodes", item, !names.is_empty(), &detail));
        }
        let iio: Vec<String> = self
            .entries("sys/bus/iio/devices", "iio:device")
            .unwrap_or_default()
            .into_iter()
            .map(|d| {
                let name = self.read(&format!("sys/bus/iio/devices/{d}/name"));
                format!("{d}={}", name.as_deref().unwrap_or("?"))
            })
            .collect();
        out.push(finding(
            "nodes",
            "iio devices",
            !iio.is_empty(),
            &iio.join(" "),
        ));
        // Force feedback: an input device whose capabilities/ff bitmap is non-zero.
        let ff: Vec<String> = self
            .entries("sys/class/input", "input")
            .unwrap_or_default()
            .into_iter()
            .filter(|d| {
                self.read(&format!("sys/class/input/{d}/capabilities/ff"))
                    .is_some_and(|bits| {
                        bits.split_whitespace()
                            .any(|w| !w.trim_start_matches('0').is_empty())
                    })
            })
            .map(|d| {
                let name = self.read(&format!("sys/class/input/{d}/name"));
                format!("{d}={}", name.as_deref().unwrap_or("?"))
            })
            .collect();
        out.push(finding(
            "nodes",
            "input force-feedback",
            !ff.is_empty(),
            &ff.join(" "),
        ));
    }

    fn power(&self, out: &mut Vec<Finding>) {
        let state = self.read("sys/power/state");
        out.push(finding(
            "power",
            "state",
            state.is_some(),
            state.as_deref().unwrap_or("absent (no CONFIG_SUSPEND)"),
        ));
        let mem_sleep = self.read("sys/power/mem_sleep");
        let s2idle = mem_sleep.as_deref().is_some_and(|m| m.contains("s2idle"));
        out.push(finding(
            "power",
            "mem_sleep has s2idle",
            s2idle,
            mem_sleep.as_deref().unwrap_or("absent"),
        ));
        for (file, missing) in [
            ("wakeup_count", "absent: system_suspend cannot autosleep"),
            (
                "wake_lock",
                "absent: needs CONFIG_PM_WAKELOCKS (suspend kill switch)",
            ),
            ("autosleep", "absent (unused by system_suspend)"),
        ] {
            let present = self.path(&format!("sys/power/{file}")).exists();
            out.push(finding(
                "power",
                file,
                present,
                if present { "" } else { missing },
            ));
        }
    }
}

fn finding(group: &str, item: &str, present: bool, detail: &str) -> Finding {
    Finding {
        group: group.into(),
        item: item.into(),
        present,
        detail: detail.into(),
    }
}

/// "none", or the count and first few names.
fn summarize(names: &[String]) -> String {
    const SHOWN: usize = 6;
    match names.len() {
        0 => "none".into(),
        n if n <= SHOWN => format!("{n}: {}", names.join(" ")),
        n => format!("{n}: {} ...", names[..SHOWN].join(" ")),
    }
}

pub fn print(findings: &[Finding], board: Option<&str>, root: &Path) {
    println!(
        "Probe of {} (board: {})",
        root.display(),
        board.unwrap_or("unknown")
    );
    let mut group = "";
    for f in findings {
        if f.group != group {
            group = &f.group;
            println!("{group}:");
        }
        println!("{f}");
    }
    let present = findings.iter().filter(|f| f.present).count();
    println!(
        "{present}/{} present (read-only; nothing was changed)",
        findings.len()
    );
}
