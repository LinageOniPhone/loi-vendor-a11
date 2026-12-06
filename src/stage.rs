//! Stage a /vendor directory from the makefile's install list, plus an optional verified
//! Orchard firmware bundle produced by `loi ipsw prepare` (`<bundle>/vendor/firmware/...`,
//! `<bundle>/firmware-manifest.toml`).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use walkdir::WalkDir;

use crate::registry::{BOARDS, Registry};
use crate::validate::AOSP_COPY_SOURCES;
use crate::vendor::{self, MAKEFILE_PATH, Makefile, Partition, TREE_PATH, VINTF_PATH};

pub const BUNDLE_MANIFEST: &str = "firmware-manifest.toml";

/// Subset of loi-cli's `FirmwareBundleManifest` this tool relies on.
#[derive(Debug, Deserialize)]
pub struct BundleManifest {
    pub board_id: String,
    pub blobs: Vec<BundleBlob>,
}

#[derive(Debug, Deserialize)]
pub struct BundleBlob {
    pub vendor_path: String,
}

#[derive(Debug, Default)]
pub struct StageReport {
    pub config_files: usize,
    pub firmware_files: usize,
    pub board: Option<String>,
    /// Registry firmware the bundle did not provide (non-fatal).
    pub missing_firmware: Vec<String>,
}

fn copy_file(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(src, dst)
        .with_context(|| format!("copying {} to {}", src.display(), dst.display()))?;
    Ok(())
}

pub fn stage(root: &Path, output: &Path, bundle: Option<&Path>) -> Result<StageReport> {
    let reg = Registry::load(root)?;
    let mk = Makefile::parse(&fs::read_to_string(root.join(MAKEFILE_PATH))?);
    let mut report = StageReport::default();
    // Vendor installs from PRODUCT_COPY_FILES, plus the VINTF manifest that the build
    // assembles from DEVICE_MANIFEST_FILE.
    let mut installs: Vec<(String, String)> = mk
        .copy_files()
        .into_iter()
        .filter_map(|(src, dst)| match vendor::partition_of(&dst) {
            Partition::Vendor(rel) => Some((src, rel.to_owned())),
            _ => None,
        })
        .collect();
    installs.push((format!("{TREE_PATH}/{VINTF_PATH}"), VINTF_PATH.to_owned()));
    for (src, dst) in installs {
        // AOSP files only exist inside a LineageOS tree; its build installs them.
        if AOSP_COPY_SOURCES.contains(&src.as_str()) {
            continue;
        }
        let rel = src
            .strip_prefix(&format!("{TREE_PATH}/"))
            .with_context(|| format!("copy source {src} is outside {TREE_PATH}"))?;
        copy_file(&root.join(rel), &output.join(dst))?;
        report.config_files += 1;
    }
    if let Some(bundle) = bundle {
        stage_firmware(&reg, bundle, output, &mut report)?;
    }
    Ok(report)
}

fn stage_firmware(
    reg: &Registry,
    bundle: &Path,
    output: &Path,
    report: &mut StageReport,
) -> Result<()> {
    let fw_src = bundle.join("vendor/firmware");
    if !fw_src.is_dir() {
        bail!(
            "expected verified firmware under {} (run `loi ipsw prepare` first)",
            fw_src.display()
        );
    }
    let manifest_path = bundle.join(BUNDLE_MANIFEST);
    if manifest_path.is_file() {
        let manifest: BundleManifest = toml::from_str(&fs::read_to_string(&manifest_path)?)
            .with_context(|| format!("parsing {}", manifest_path.display()))?;
        if !BOARDS.contains(&manifest.board_id.as_str()) {
            bail!(
                "bundle is for board {}, not an Apple A11 iPhone X",
                manifest.board_id
            );
        }
        for blob in &manifest.blobs {
            let rel = blob
                .vendor_path
                .strip_prefix("/vendor/")
                .filter(|r| r.starts_with("firmware/") && !r.contains(".."))
                .with_context(|| format!("bad vendor_path {} in manifest", blob.vendor_path))?;
            if !bundle.join("vendor").join(rel).is_file() {
                bail!(
                    "manifest lists {} but the bundle lacks it",
                    blob.vendor_path
                );
            }
        }
        report.missing_firmware = reg
            .firmware_for(&manifest.board_id)
            .filter(|fw| !fw_src.join(fw).is_file())
            .map(str::to_owned)
            .collect();
        report.board = Some(manifest.board_id);
    }
    for entry in WalkDir::new(&fw_src) {
        let entry = entry?;
        if entry.file_type().is_file() {
            let rel = entry.path().strip_prefix(&fw_src)?;
            copy_file(entry.path(), &output.join("firmware").join(rel))?;
            report.firmware_files += 1;
        }
    }
    Ok(())
}
