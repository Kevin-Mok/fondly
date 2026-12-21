//! Freedesktop thumbnail cache and decoding. Card S2.
use crate::types::Tier;
use std::io;
use std::path::{Path, PathBuf};

/// Width, height, and straight-alpha RGBA8 rows from the top.
pub type Rgba = (u32, u32, Vec<u8>);

/// `$XDG_CACHE_HOME/thumbnails`, or `~/.cache/thumbnails`.
pub fn cache_root() -> PathBuf {
    todo!("S2")
}

pub fn uri(_path: &Path) -> String {
    todo!("S2")
}

pub fn cache_file(_root: &Path, _path: &Path, _tier: Tier) -> PathBuf {
    todo!("S2")
}

/// Smallest cached size >= tier that is still current, scaled down to tier.
pub fn read(_root: &Path, _path: &Path, _mtime: i64, _tier: Tier) -> Option<Rgba> {
    todo!("S2")
}

pub fn write(
    _root: &Path,
    _path: &Path,
    _mtime: i64,
    _tier: Tier,
    _image: &Rgba,
) -> io::Result<()> {
    todo!("S2")
}

/// The preview stored inside a photo, upright. `head` is the first 128 KB of the file. Never cache it.
pub fn quick(_path: &Path, _head: &[u8]) -> Option<Rgba> {
    todo!("S2")
}

/// `bytes` is the whole file. `path` is for the external tools.
pub fn decode(_path: &Path, _bytes: &[u8], _max_side: u32) -> Result<Rgba, String> {
    todo!("S2")
}

/// The frame at half the duration.
pub fn video_frame(_path: &Path, _max_side: u32) -> Result<Rgba, String> {
    todo!("S2")
}
