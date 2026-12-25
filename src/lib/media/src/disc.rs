//! What kind of video disc a mounted filesystem is: devd says it of every
//! drive, and `matte-disc` reads the disc itself.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dvd,
    Bluray,
}

impl Kind {
    /// As the viewer reads it.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Dvd => "DVD",
            Kind::Bluray => "Blu-ray",
        }
    }

    /// Its URIs' scheme.
    pub fn scheme(self) -> &'static str {
        match self {
            Kind::Dvd => "dvd",
            Kind::Bluray => "bluray",
        }
    }

    /// The container a title's bytes are, for FFmpeg.
    pub fn format(self) -> &'static str {
        match self {
            Kind::Dvd => "mpeg",
            Kind::Bluray => "mpegts",
        }
    }
}

/// An entry of `dir` named `name`, whatever its case (an ISO 9660 mount
/// may show names in lower case).
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .map(|e| e.path())
}

/// What kind of video disc the filesystem at `root` is, if one: a Blu-ray
/// has `BDMV/index.bdmv`, a DVD `VIDEO_TS/VIDEO_TS.IFO`. A copy of a disc
/// on a USB drive counts too.
pub fn detect(root: &Path) -> Option<Kind> {
    if child(root, "BDMV")
        .and_then(|d| child(&d, "index.bdmv"))
        .is_some()
    {
        return Some(Kind::Bluray);
    }
    if child(root, "VIDEO_TS")
        .and_then(|d| child(&d, "VIDEO_TS.IFO"))
        .is_some()
    {
        return Some(Kind::Dvd);
    }
    None
}
