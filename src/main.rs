use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use walkdir::WalkDir;

#[derive(Debug, Parser)]
#[command(
    name = "loi-vendor-pack",
    about = "Validate and stage the Apple A11 Project Treble /vendor tree + private IPSW firmware"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate vendor etc/ files and HAL bridge definitions
    Validate {
        #[arg(long, default_value = ".")]
        root: PathBuf,
    },
    /// Stage /vendor into an output directory and optionally overlay a private IPSW firmware bundle
    Stage {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        firmware_bundle: Option<PathBuf>,
    },
}

#[derive(Debug, Deserialize)]
struct BridgeRegistry {
    bridge: Vec<BridgeEntry>,
}

#[derive(Debug, Deserialize)]
struct BridgeEntry {
    name: String,
    firmware_dir: String,
    kernel_interface: String,
    android_hal: String,
    fallback: String,
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<usize> {
    let mut copied = 0;
    for entry in WalkDir::new(src) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(src)?;
        let dst_path = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&dst_path)?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = dst_path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), &dst_path)?;
            copied += 1;
        }
    }
    Ok(copied)
}

pub fn validate_vendor_tree(root: &Path) -> Result<usize> {
    let required = [
        "etc/init/init.apple_a11.rc",
        "etc/fstab.apple_a11",
        "etc/ueventd.apple_a11.rc",
        "etc/vintf/manifest.xml",
        "bridges/subsystems.toml",
    ];
    for rel in required {
        let p = root.join(rel);
        if !p.is_file() {
            bail!("missing required vendor file: {}", p.display());
        }
    }
    let reg_text = fs::read_to_string(root.join("bridges/subsystems.toml"))?;
    let reg: BridgeRegistry = toml::from_str(&reg_text)?;
    if reg.bridge.len() < 8 {
        bail!(
            "expected full Apple A11 subsystem bridge registry, found {}",
            reg.bridge.len()
        );
    }
    for b in &reg.bridge {
        if b.name.is_empty()
            || b.firmware_dir.is_empty()
            || b.kernel_interface.is_empty()
            || b.android_hal.is_empty()
            || b.fallback.is_empty()
        {
            bail!("incomplete bridge definition for {}", b.name);
        }
    }
    Ok(reg.bridge.len())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Validate { root } => {
            let count = validate_vendor_tree(&root)?;
            println!("Vendor tree valid ({count} subsystem HAL bridges declared).");
        }
        Command::Stage {
            root,
            output,
            firmware_bundle,
        } => {
            validate_vendor_tree(&root)?;
            let etc_copied = copy_dir_recursive(&root.join("etc"), &output.join("etc"))?;
            let mut fw_copied = 0;
            if let Some(bundle) = firmware_bundle {
                let fw_src = bundle.join("vendor/firmware");
                if !fw_src.is_dir() {
                    bail!(
                        "expected private IPSW firmware under {} (run `loi ipsw bundle` first)",
                        fw_src.display()
                    );
                }
                fw_copied =
                    copy_dir_recursive(&fw_src, &output.join("firmware")).with_context(|| {
                        format!("failed copying firmware from {}", fw_src.display())
                    })?;
            }
            println!(
                "Staged vendor tree to {} ({etc_copied} config files, {fw_copied} private IPSW firmware blobs).",
                output.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_apple_a11_vendor_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let bridges = validate_vendor_tree(root).unwrap();
        assert_eq!(bridges, 10);
    }
}
