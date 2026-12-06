//! The panel backlight under /sys/class/backlight, independent of binder so
//! it can be tested on the host.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const SYSFS_BACKLIGHT: &str = "/sys/class/backlight";

pub struct Backlight {
    dir: PathBuf,
    max: u32,
}

impl Backlight {
    /// The first backlight device under `class_dir` with a usable `max_brightness`.
    pub fn find(class_dir: &Path) -> io::Result<Self> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(class_dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        dirs.sort();
        for dir in dirs {
            let max = fs::read_to_string(dir.join("max_brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok());
            if let Some(max) = max.filter(|m| *m > 0) {
                return Ok(Self { dir, max });
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no backlight in {}", class_dir.display()),
        ))
    }

    pub fn name(&self) -> String {
        self.dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Writes the level for an ARGB light colour, as the framework sends it
    /// (grey for the backlight; alpha ignored).
    pub fn set_color(&self, argb: i32) -> io::Result<u32> {
        let level = level(argb, self.max);
        fs::write(self.dir.join("brightness"), level.to_string())?;
        Ok(level)
    }
}

/// Perceived luminance of the colour (ITU-R BT.601 weights), 0..=255, scaled
/// to `max`. Any non-black colour stays at least 1, so the panel never turns
/// off for a dim but non-zero setting; black is 0 (off).
pub fn level(argb: i32, max: u32) -> u32 {
    let c = argb as u32;
    let (r, g, b) = ((c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff);
    let luma = (77 * r + 150 * g + 29 * b) >> 8;
    if luma == 0 {
        return 0;
    }
    ((luma * max + 127) / 255).max(1)
}
