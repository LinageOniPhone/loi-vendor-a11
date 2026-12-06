use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

mod probe;
mod registry;
mod stage;
mod validate;
mod vendor;

/// The lights HAL's backlight logic (hal/lights), tested on the host; the
/// binder side builds only inside the LineageOS tree.
#[cfg(test)]
#[path = "../hal/lights/backlight.rs"]
mod backlight;
#[cfg(test)]
mod tests;

#[derive(Debug, Parser)]
#[command(
    name = "loi-vendor-pack",
    about = "Validate, stage and probe the Apple A11 (iPhone X) Android vendor tree"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Cross-check bridges/subsystems.toml against VINTF, apple-a11-vendor.mk, fstab and init
    Validate {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Orchard checkout to compare feature states and firmware recipes against
        #[arg(long)]
        orchard: Option<PathBuf>,
    },
    /// Stage /vendor files into a directory, optionally adding a verified firmware bundle
    Stage {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long)]
        output: PathBuf,
        /// Output of `loi ipsw prepare` (contains vendor/firmware/ and firmware-manifest.toml)
        #[arg(long)]
        firmware_bundle: Option<PathBuf>,
    },
    /// Report which registry drivers and device nodes exist (read-only)
    Probe {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Filesystem root to inspect (sysfs under <sysroot>/sys, firmware under <sysroot>/vendor)
        #[arg(long, default_value = "/")]
        sysroot: PathBuf,
        /// Board to check firmware for (default: from the devicetree)
        #[arg(long, value_parser = ["d22", "d221"])]
        board: Option<String>,
        /// Print genfscon lines for this boot's real sysfs paths instead of the report
        #[arg(long)]
        genfs: bool,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Validate { root, orchard } => {
            let s = validate::validate(&root, orchard.as_deref())?;
            println!(
                "Vendor tree valid: {} bridges, {} packages{}.",
                s.bridges,
                s.packages,
                if s.orchard_checked {
                    ", matches Orchard"
                } else {
                    ""
                }
            );
            println!("  VINTF advertises: {}", s.advertised.join(", "));
            println!("  Planned (withheld): {}", s.withheld.join(", "));
        }
        Command::Stage {
            root,
            output,
            firmware_bundle,
        } => {
            validate::validate(&root, None)?;
            let r = stage::stage(&root, &output, firmware_bundle.as_deref())?;
            println!(
                "Staged {} ({} config files, {} firmware files{}).",
                output.display(),
                r.config_files,
                r.firmware_files,
                r.board.map(|b| format!(" for {b}")).unwrap_or_default()
            );
            for fw in &r.missing_firmware {
                eprintln!("warning: bundle has no firmware/{fw}");
            }
        }
        Command::Probe {
            root,
            sysroot,
            board,
            genfs,
        } => {
            let reg = registry::Registry::load(&root)?;
            let p = probe::Probe::new(&sysroot);
            let board = board.or_else(|| p.board().map(str::to_owned));
            if !sysroot.is_dir() {
                bail!("{} is not a directory", sysroot.display());
            }
            if genfs {
                for line in p.genfs() {
                    println!("{line}");
                }
                return Ok(());
            }
            probe::print(&p.run(&reg, board.as_deref()), board.as_deref(), &sysroot);
        }
    }
    Ok(())
}
