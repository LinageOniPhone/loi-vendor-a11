//! Minimal parsers for the Android vendor entry points this tree ships: VINTF manifest,
//! product makefile and fstab. They understand exactly the subset the files use.

use std::collections::BTreeMap;

pub const VINTF_PATH: &str = "etc/vintf/manifest.xml";
pub const MAKEFILE_PATH: &str = "apple-a11-vendor.mk";
pub const FSTAB_PATH: &str = "etc/fstab.apple_a11";
pub const INIT_PATH: &str = "etc/init/init.apple_a11.rc";
pub const UEVENTD_PATH: &str = "etc/ueventd.apple_a11.rc";
pub const BOARD_PATH: &str = "BoardConfigVendor.mk";
pub const SEPOLICY_DIR: &str = "sepolicy/vendor";
/// Where the device tree checks this repository out (`vendor/apple/a11`).
pub const TREE_PATH: &str = "vendor/apple/a11";

/// One `<hal>` element of a VINTF manifest.
#[derive(Debug, PartialEq, Eq)]
pub struct VintfHal {
    pub format: String,
    pub name: String,
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = rest[start..]
            .find("-->")
            .map_or("", |end| &rest[start + end + 3..]);
    }
    out.push_str(rest);
    out
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let len = text[start..].find(close)?;
    Some(text[start..start + len].trim())
}

pub fn vintf_hals(xml: &str) -> Vec<VintfHal> {
    let xml = strip_xml_comments(xml);
    xml.split("<hal")
        .skip(1)
        .filter(|chunk| chunk.starts_with([' ', '>', '\n', '\t']))
        .map(|chunk| {
            let body = chunk.split("</hal>").next().unwrap_or(chunk);
            VintfHal {
                format: between(body, "format=\"", "\"")
                    .unwrap_or("hidl")
                    .to_owned(),
                name: between(body, "<name>", "</name>").unwrap_or("").to_owned(),
            }
        })
        .collect()
}

/// A GNU make file reduced to its logical lines (comments dropped, `\` joined).
pub struct Makefile {
    raw: String,
    lines: Vec<String>,
    vars: BTreeMap<String, String>,
}

impl Makefile {
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        let mut current = String::new();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim_end();
            if let Some(cont) = line.strip_suffix('\\') {
                current.push_str(cont);
                current.push(' ');
                continue;
            }
            current.push_str(line);
            if !current.trim().is_empty() {
                lines.push(current.trim().to_owned());
            }
            current.clear();
        }
        let mut vars = BTreeMap::new();
        for line in &lines {
            if let Some((name, value)) = line.split_once(":=") {
                vars.insert(name.trim().to_owned(), value.trim().to_owned());
            }
        }
        Self {
            raw: text.to_owned(),
            lines,
            vars,
        }
    }

    /// Values appended or assigned to `var`, with simple `$(VAR)` references expanded.
    pub fn list(&self, var: &str) -> Vec<String> {
        self.lines
            .iter()
            .filter_map(|line| {
                let rest = line.strip_prefix(var)?.trim_start();
                rest.strip_prefix("+=")
                    .or_else(|| rest.strip_prefix(":="))
                    .or_else(|| rest.strip_prefix('='))
            })
            .flat_map(str::split_whitespace)
            .map(|word| self.expand(word))
            .collect()
    }

    fn expand(&self, word: &str) -> String {
        self.vars.iter().fold(word.to_owned(), |acc, (k, v)| {
            acc.replace(&format!("$({k})"), v)
        })
    }

    /// `PRODUCT_COPY_FILES` as `(source, destination)`, skipping `$(call ...)` generators.
    pub fn copy_files(&self) -> Vec<(String, String)> {
        self.list("PRODUCT_COPY_FILES")
            .into_iter()
            .filter(|w| !w.starts_with("$(call"))
            .filter_map(|w| {
                let (src, dst) = w.split_once(':')?;
                Some((src.to_owned(), dst.to_owned()))
            })
            .collect()
    }

    /// Substring search over the raw text, comments included.
    pub fn mentions(&self, needle: &str) -> bool {
        self.raw.contains(needle)
    }
}

/// Install location of a `PRODUCT_COPY_FILES` destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partition<'a> {
    Vendor(&'a str),
    Ramdisk(&'a str),
    Other(&'a str),
}

pub fn partition_of(dst: &str) -> Partition<'_> {
    if let Some(rest) = dst.strip_prefix("$(TARGET_COPY_OUT_VENDOR)/") {
        Partition::Vendor(rest)
    } else if let Some(rest) = dst.strip_prefix("$(TARGET_COPY_OUT_RAMDISK)/") {
        Partition::Ramdisk(rest)
    } else {
        Partition::Other(dst)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FstabEntry {
    pub source: String,
    pub mount_point: String,
    pub fs_type: String,
    pub mnt_flags: String,
    pub fs_mgr_flags: Vec<String>,
}

impl FstabEntry {
    pub fn label(&self) -> Option<&str> {
        self.source.strip_prefix("/dev/block/by-name/")
    }

    pub fn has_flag(&self, flag: &str) -> bool {
        self.fs_mgr_flags
            .iter()
            .any(|f| f == flag || f.starts_with(&format!("{flag}=")))
    }
}

pub fn parse_fstab(text: &str) -> Result<Vec<FstabEntry>, String> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .map(|(n, line)| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() != 5 {
                return Err(format!(
                    "fstab line {n}: expected 5 fields, got {}",
                    f.len()
                ));
            }
            Ok(FstabEntry {
                source: f[0].into(),
                mount_point: f[1].into(),
                fs_type: f[2].into(),
                mnt_flags: f[3].into(),
                fs_mgr_flags: f[4].split(',').map(str::to_owned).collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vintf_ignores_commented_hals() {
        let xml = r#"<manifest><!-- <hal format="aidl"><name>android.hardware.audio.core</name></hal> -->
            <hal format="aidl"><name>android.hardware.power</name></hal>
            <hal format="hidl"><name>android.hardware.foo</name></hal></manifest>"#;
        let hals = vintf_hals(xml);
        assert_eq!(hals.len(), 2);
        assert_eq!(hals[0].name, "android.hardware.power");
        assert_eq!(hals[1].format, "hidl");
    }

    #[test]
    fn makefile_joins_continuations_and_expands_vars() {
        let mk = Makefile::parse(
            "P := vendor/x # path\nPRODUCT_PACKAGES += \\\n    a \\\n    b\nPRODUCT_COPY_FILES += \\\n    $(P)/f:$(TARGET_COPY_OUT_VENDOR)/etc/f \\\n    $(call find-copy-subdir-files,*,d,e)\n",
        );
        assert_eq!(mk.list("PRODUCT_PACKAGES"), ["a", "b"]);
        assert_eq!(
            mk.copy_files(),
            [(
                "vendor/x/f".to_owned(),
                "$(TARGET_COPY_OUT_VENDOR)/etc/f".to_owned()
            )]
        );
        assert_eq!(
            partition_of("$(TARGET_COPY_OUT_VENDOR)/etc/f"),
            Partition::Vendor("etc/f")
        );
    }

    #[test]
    fn fstab_rejects_short_lines() {
        assert!(parse_fstab("/dev/a /system erofs ro\n").is_err());
        let e = parse_fstab(
            "# c\n/dev/block/by-name/loi_vendor /vendor ext4 ro wait,first_stage_mount\n",
        )
        .unwrap();
        assert_eq!(e[0].label(), Some("loi_vendor"));
        assert!(e[0].has_flag("first_stage_mount"));
    }
}
