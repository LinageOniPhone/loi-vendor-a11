//! `bridges/subsystems.toml`: the single source of truth for every Apple A11 subsystem.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

pub const REGISTRY_PATH: &str = "bridges/subsystems.toml";
pub const SCHEMA: u32 = 2;
/// Orchard board ids this vendor tree serves (iPhone10,3 and iPhone10,6).
pub const BOARDS: [&str; 2] = ["d22", "d221"];
/// Orchard feature states (orchard/features.toml).
pub const FEATURE_STATES: [&str; 4] = ["working", "untested", "missing", "none"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub schema: u32,
    pub bridge: Vec<Bridge>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    pub name: String,
    pub orchard_features: Vec<String>,
    pub kernel_drivers: Vec<String>,
    /// Firmware shared by both boards, relative to /vendor/firmware.
    pub firmware: Vec<String>,
    /// Board-specific firmware, relative to /vendor/firmware.
    #[serde(default)]
    pub board_firmware: BTreeMap<String, Vec<String>>,
    /// Paths relative to /sys that show the kernel side is alive.
    pub sysfs: Vec<String>,
    pub fallback: String,
    /// Orchard device.toml `[features]` states, per board.
    #[serde(default)]
    pub orchard: BTreeMap<String, BTreeMap<String, String>>,
    pub hal: Hal,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hal {
    pub status: HalStatus,
    pub aidl: Vec<String>,
    pub packages: Vec<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HalStatus {
    Advertised,
    Software,
    KernelOnly,
    Withheld,
}

impl HalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Advertised => "advertised",
            Self::Software => "software",
            Self::KernelOnly => "kernel-only",
            Self::Withheld => "withheld",
        }
    }
}

impl Registry {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(REGISTRY_PATH);
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn with_status(&self, status: HalStatus) -> impl Iterator<Item = &Bridge> {
        self.bridge.iter().filter(move |b| b.hal.status == status)
    }

    /// AIDL HALs that must appear in the VINTF manifest.
    pub fn advertised_hals(&self) -> BTreeSet<&str> {
        self.with_status(HalStatus::Advertised)
            .flat_map(|b| b.hal.aidl.iter().map(String::as_str))
            .collect()
    }

    /// AIDL HALs that must NOT appear in the VINTF manifest yet.
    pub fn withheld_hals(&self) -> BTreeSet<&str> {
        self.with_status(HalStatus::Withheld)
            .flat_map(|b| b.hal.aidl.iter().map(String::as_str))
            .collect()
    }

    /// Modules apple-a11-vendor.mk must build (advertised HALs + software fallbacks).
    pub fn packages(&self) -> BTreeSet<&str> {
        self.bridge
            .iter()
            .filter(|b| matches!(b.hal.status, HalStatus::Advertised | HalStatus::Software))
            .flat_map(|b| b.hal.packages.iter().map(String::as_str))
            .collect()
    }

    /// Every firmware file a board needs, relative to /vendor/firmware.
    pub fn firmware_for<'a>(&'a self, board: &'a str) -> impl Iterator<Item = &'a str> {
        self.bridge.iter().flat_map(move |b| b.firmware_for(board))
    }
}

impl Bridge {
    pub fn firmware_for<'a>(&'a self, board: &str) -> impl Iterator<Item = &'a str> {
        self.firmware
            .iter()
            .chain(self.board_firmware.get(board).into_iter().flatten())
            .map(String::as_str)
    }

    /// True if any board has one of this bridge's features at least "untested" in Orchard,
    /// or (for subsystems not tracked in Orchard's feature vocabulary) if kernel drivers are listed.
    pub fn has_linux_driver(&self) -> bool {
        if self.orchard_features.is_empty() {
            !self.kernel_drivers.is_empty()
        } else {
            self.orchard
                .values()
                .flat_map(BTreeMap::values)
                .any(|s| s == "working" || s == "untested")
        }
    }
}
