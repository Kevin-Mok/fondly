//! Freedesktop thumbnail cache and decoding. Card S2.
use crate::types::Tier;
use rune::{ImageLimits, encode_png_rgba8, raster_rgba_contain};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Width, height, and straight-alpha RGBA8 rows from the top.
pub type Rgba = (u32, u32, Vec<u8>);

const TIERS: [Tier; 4] = [Tier::Normal, Tier::Large, Tier::XLarge, Tier::XxLarge];

/// Freedesktop folder name for a tier.
fn tier_dir(tier: Tier) -> &'static str {
    match tier {
        Tier::Normal => "normal",
        Tier::Large => "large",
        Tier::XLarge => "x-large",
        Tier::XxLarge => "xx-large",
    }
}

/// `$XDG_CACHE_HOME/thumbnails`, or `~/.cache/thumbnails`.
///
/// A relative `XDG_CACHE_HOME` or `HOME` is ignored, and the result is always
/// absolute, so a thumbnail can never be written inside a folder of photos.
pub fn cache_root() -> PathBuf {
    let xdg = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty());
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty());
    root_from(xdg.as_deref(), home.as_deref(), &std::env::temp_dir())
}

fn root_from(xdg: Option<&OsStr>, home: Option<&OsStr>, temp: &Path) -> PathBuf {
    let absolute = |value: Option<&OsStr>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(dir) = absolute(xdg) {
        return dir.join("thumbnails");
    }
    if let Some(dir) = absolute(home) {
        return dir.join(".cache").join("thumbnails");
    }
    // Even the last resort must be absolute: `temp_dir()` honours a relative `TMPDIR`.
    let temp = if temp.is_absolute() {
        temp.to_path_buf()
    } else {
        PathBuf::from("/tmp")
    };
    temp.join("thumbnails")
}

pub fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        let safe = matches!(
            b,
            b'A'..=b'Z'
                | b'a'..=b'z'
                | b'0'..=b'9'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b'-'
                | b'.'
                | b'/'
                | b':'
                | b'='
                | b'@'
                | b'_'
                | b'~'
        );
        if safe {
            out.push(b as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

pub fn cache_file(root: &Path, path: &Path, tier: Tier) -> PathBuf {
    root.join(tier_dir(tier))
        .join(format!("{:x}.png", md5::compute(uri(path))))
}

/// Smallest cached size >= tier that is still current, scaled down to tier.
pub fn read(root: &Path, path: &Path, mtime: i64, tier: Tier) -> Option<Rgba> {
    for t in TIERS {
        if t < tier {
            continue;
        }
        let file = cache_file(root, path, t);
        let Ok(bytes) = fs::read(&file) else {
            continue;
        };
        if !is_current(&file, mtime, &bytes) {
            continue;
        }
        if let Some(image) = contain(&bytes, tier as u32) {
            return Some(image);
        }
    }
    None
}

fn is_current(file: &Path, mtime: i64, png: &[u8]) -> bool {
    match png_text_value(png, "Thumb::MTime") {
        Some(stored) => stored.trim().parse::<i64>() == Ok(mtime),
        // pcmanfm's own video thumbnails carry no Thumb::MTime; accept one that is newer than the original.
        None => file_secs(file).is_some_and(|png_secs| png_secs > mtime),
    }
}

fn file_secs(path: &Path) -> Option<i64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

pub fn write(root: &Path, path: &Path, mtime: i64, tier: Tier, image: &Rgba) -> io::Result<()> {
    let (w, h, rgba) = image;
    let png = encode_png_rgba8(*w, *h, rgba).map_err(|e| io::Error::other(e.to_string()))?;
    let png = insert_text_chunks(
        &png,
        &[
            ("Thumb::URI", uri(path)),
            ("Thumb::MTime", mtime.to_string()),
        ],
    )?;
    let dir = root.join(tier_dir(tier));
    create_private_dir(&dir)?;
    let target = cache_file(root, path, tier);
    let tmp = dir.join(format!(
        ".{}-{}-{}.tmp",
        std::process::id(),
        next_id(),
        target
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("thumb")
    ));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        std::io::Write::write_all(&mut file, &png)?;
        drop(file);
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Creates `dir` and its missing parents with mode 0700. Folders that already
/// exist are left exactly as they are.
fn create_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true).mode(0o700).create(dir)
}

/// Decode RGBA bytes contained in a `side` box.
fn contain(bytes: &[u8], side: u32) -> Option<Rgba> {
    if bytes.is_empty() || side == 0 {
        return None;
    }
    raster_rgba_contain(bytes, side, side, ImageLimits::new()).ok()
}

/// The preview stored inside a photo, upright. `head` is the first 128 KB of the file. Never cache it.
pub fn quick(path: &Path, head: &[u8]) -> Option<Rgba> {
    if is_heic(head) {
        let out = temp_out("png").ok()?;
        let mut cmd = Command::new("heif-thumbnailer");
        cmd.arg("-s").arg("512").arg(path).arg(&out);
        let png = run_tool(&mut cmd, &out, TOOL_LIMIT)?;
        return contain(&png, 4096);
    }
    let tiff = jpeg_exif_tiff(head)?;
    let (offset, len, orientation) = exif_preview(tiff)?;
    let preview = tiff.get(offset..offset.checked_add(len)?)?;
    let (w, h, rgba) = contain(preview, 4096)?;
    Some(rotate_orientation(w, h, rgba, orientation))
}

/// `bytes` is the whole file. `path` is for the external tools.
pub fn decode(path: &Path, bytes: &[u8], max_side: u32) -> Result<Rgba, String> {
    if bytes.is_empty() {
        return Err(format!("{}: empty file", path.display()));
    }
    let side = max_side.clamp(1, 8192);
    if is_heic(bytes)
        && let Some(image) = heic_decode(path, bytes, side)
    {
        return Ok(image);
    }
    if let Some(image) = contain(bytes, side) {
        return Ok(image);
    }
    if let Some(image) = ffmpeg_open(path, side) {
        return Ok(image);
    }
    Err(format!("{}: no decoder could read it", path.display()))
}

/// HEIC through the libheif tools, falling back to Rune's own decoder.
fn heic_decode(path: &Path, bytes: &[u8], side: u32) -> Option<Rgba> {
    heic_tool(path, side).or_else(|| contain(bytes, side))
}

/// One timed run of `heif-thumbnailer` or `heif-convert`.
fn heic_tool(path: &Path, side: u32) -> Option<Rgba> {
    if side <= 1024 {
        let out = temp_out("png").ok()?;
        let mut cmd = Command::new("heif-thumbnailer");
        cmd.arg("-p").arg("-s").arg(side.to_string()).arg(path).arg(&out);
        let png = run_tool(&mut cmd, &out, TOOL_LIMIT)?;
        contain(&png, side)
    } else {
        let out = temp_out("jpg").ok()?;
        let mut cmd = Command::new("heif-convert");
        cmd.arg("-q").arg("92").arg(path).arg(&out);
        let jpg = run_tool(&mut cmd, &out, TOOL_LIMIT)?;
        contain(&jpg, side)
    }
}

/// The `scale` filter both ffmpeg decoders share.
///
/// It fits the image in a `side` box but never enlarges it: `scale={side}:{side}` alone blew a
/// 320x180 frame up to 8192x4608. `force_original_aspect_ratio=decrease` still keeps the
/// aspect ratio, so a 320x180 frame in a 128 box comes back 128x72.
fn scale_filter(side: u32) -> String {
    format!("scale='min({side},iw)':'min({side},ih)':force_original_aspect_ratio=decrease")
}

/// Opened both damaged JPEGs here when Rune's decoder rejected them.
fn ffmpeg_open(path: &Path, side: u32) -> Option<Rgba> {
    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-v")
        .arg("error")
        .arg("-threads")
        .arg("1")
        .arg("-i")
        .arg(path)
        .arg("-an")
        .arg("-sn")
        .arg("-frames:v")
        .arg("1")
        .arg("-vf")
        .arg(scale_filter(side))
        .arg("-f")
        .arg("image2pipe")
        .arg("-c:v")
        .arg("png")
        .arg("-");
    let out = temp_out("bin").ok()?;
    let bytes = run_tool(&mut cmd, &out, TOOL_LIMIT)?;
    contain(&bytes, side)
}

/// The frame at half the duration.
pub fn video_frame(path: &Path, max_side: u32) -> Result<Rgba, String> {
    let duration = probe_duration(path);
    let half = duration / 2.0;
    let side = max_side.clamp(1, 8192);
    for step in 0..3 {
        let mut cmd = Command::new("ffmpeg");
        cmd.arg("-v").arg("error").arg("-threads").arg("1");
        match step {
            0 => {
                cmd.arg("-skip_frame")
                    .arg("nokey")
                    .arg("-noaccurate_seek")
                    .arg("-ss")
                    .arg(format!("{half:.3}"));
            }
            1 => {
                cmd.arg("-ss").arg(format!("{half:.3}"));
            }
            _ => {}
        }
        cmd.arg("-i")
            .arg(path)
            .arg("-an")
            .arg("-sn")
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg(scale_filter(side))
            .arg("-f")
            .arg("image2pipe")
            .arg("-c:v")
            .arg("png")
            .arg("-");
        let out = match temp_out("bin") {
            Ok(out) => out,
            Err(_) => continue,
        };
        if let Some(bytes) = run_tool(&mut cmd, &out, TOOL_LIMIT)
            && let Some(image) = contain(&bytes, side)
        {
            return Ok(image);
        }
    }
    Err(format!("{}: ffmpeg gave no frame", path.display()))
}

fn probe_duration(path: &Path) -> f64 {
    let Ok(out) = temp_out("txt") else {
        return 0.0;
    };
    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "csv=p=0",
    ])
    .arg(path);
    match run_tool(&mut cmd, &out, TOOL_LIMIT) {
        Some(bytes) => String::from_utf8_lossy(&bytes)
            .trim()
            .parse()
            .unwrap_or(0.0),
        None => 0.0,
    }
}

/// Every external tool gets at most this long, so one damaged file cannot
/// block a worker forever.
const TOOL_LIMIT: Duration = Duration::from_secs(20);

/// Runs `cmd` with `stdout` in `out`, killing it after `limit`.
///
/// The tools that are handed `out` as their own last argument (`heif-thumbnailer`,
/// `heif-convert`) write it themselves and leave `stdout` empty, which is fine:
/// either way the file is read once and always deleted. A timeout, a failed
/// spawn or a non-zero exit is a plain `None`, so the caller falls through to
/// the next decoder exactly as for any other tool failure.
fn run_tool(cmd: &mut Command, out: &Path, limit: Duration) -> Option<Vec<u8>> {
    let status = (|| {
        let file = fs::File::create(out).ok()?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::from(file))
            .stderr(Stdio::null());
        let mut child = cmd.spawn().ok()?;
        let deadline = Instant::now() + limit;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => {}
                Err(_) => break None,
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    })();
    let bytes = match status {
        Some(status) if status.success() => fs::read(out).ok(),
        _ => None,
    };
    let _ = fs::remove_file(out);
    bytes
}

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn next_id() -> u64 {
    TEMP_ID.fetch_add(1, Ordering::Relaxed)
}

fn temp_out(ext: &str) -> io::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for _ in 0..64 {
        let path = dir.join(format!(
            "fondly-{}-{}-{nanos}.{ext}",
            std::process::id(),
            next_id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no unique temp file name"))
}

fn is_heic(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let brand = &bytes[8..12];
    brand == b"heic"
        || brand == b"heix"
        || brand == b"hevc"
        || brand == b"hevx"
        || brand == b"heim"
        || brand == b"heis"
        || brand == b"mif1"
        || brand == b"msf1"
        || brand == b"mif2"
}

/// TIFF bytes of the first EXIF APP1 segment in `head`, after the `Exif\0\0` marker.
fn jpeg_exif_tiff(head: &[u8]) -> Option<&[u8]> {
    if head.len() < 4 || head[0] != 0xff || head[1] != 0xd8 {
        return None;
    }
    let mut at = 2;
    while at + 4 <= head.len() {
        if head[at] != 0xff {
            return None;
        }
        let marker = head[at + 1];
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xda || marker == 0xd9 {
            return None;
        }
        let len = u16::from_be_bytes([head[at + 2], head[at + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let segment = head.get(at + 4..at + 2 + len)?;
        if marker == 0xe1
            && let Some(tiff) = segment.strip_prefix(b"Exif\0\0")
        {
            return Some(tiff);
        }
        at += 2 + len;
    }
    None
}

struct Tiff<'a> {
    data: &'a [u8],
    big: bool,
}

impl<'a> Tiff<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let magic = data.get(0..2)?;
        let big = if magic == b"II" {
            false
        } else if magic == b"MM" {
            true
        } else {
            return None;
        };
        let tiff = Self { data, big };
        if tiff.u16(2)? != 42 {
            return None;
        }
        Some(tiff)
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = self.data.get(at..at + 2)?;
        Some(if self.big {
            u16::from_be_bytes([bytes[0], bytes[1]])
        } else {
            u16::from_le_bytes([bytes[0], bytes[1]])
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = self.data.get(at..at + 4)?;
        Some(if self.big {
            u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        })
    }
}

fn find_tag(tiff: &Tiff<'_>, ifd: usize, tag: u16) -> Option<u32> {
    let count = tiff.u16(ifd)? as usize;
    let mut at = ifd + 2;
    for _ in 0..count {
        if tiff.u16(at)? == tag {
            return match tiff.u16(at + 2)? {
                3 => tiff.u16(at + 8).map(u32::from),
                4 => tiff.u32(at + 8),
                _ => None,
            };
        }
        at += 12;
    }
    None
}

fn next_ifd(tiff: &Tiff<'_>, ifd: usize) -> Option<usize> {
    let count = tiff.u16(ifd)? as usize;
    Some(tiff.u32(ifd + 2 + 12 * count)? as usize)
}

/// IFD1 preview: offset and length from the TIFF header, plus the main orientation.
fn exif_preview(tiff_data: &[u8]) -> Option<(usize, usize, u16)> {
    let tiff = Tiff::new(tiff_data)?;
    let ifd0 = tiff.u32(4)? as usize;
    let orientation = find_tag(&tiff, ifd0, 0x0112).unwrap_or(1) as u16;
    let ifd1 = next_ifd(&tiff, ifd0)?;
    if ifd1 == 0 {
        return None;
    }
    let offset = find_tag(&tiff, ifd1, 0x0201)? as usize;
    let len = find_tag(&tiff, ifd1, 0x0202)? as usize;
    if len == 0 {
        return None;
    }
    Some((offset, len, orientation))
}

fn rotate_orientation(w: u32, h: u32, rgba: Vec<u8>, orientation: u16) -> Rgba {
    if !(2..=8).contains(&orientation) {
        return (w, h, rgba);
    }
    let (dw, dh) = match orientation {
        5..=8 => (h, w),
        _ => (w, h),
    };
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for ny in 0..dh {
        for nx in 0..dw {
            let (sx, sy) = match orientation {
                2 => (w - 1 - nx, ny),
                3 => (w - 1 - nx, h - 1 - ny),
                4 => (nx, h - 1 - ny),
                5 => (ny, nx),
                6 => (ny, h - 1 - nx),
                7 => (w - 1 - ny, h - 1 - nx),
                _ => (w - 1 - ny, nx),
            };
            let src = ((sy as usize * w as usize) + sx as usize) * 4;
            let dst = ((ny as usize * dw as usize) + nx as usize) * 4;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (dw, dh, out)
}

/// Inserts `tEXt` chunks right after the IHDR, at byte 33.
fn insert_text_chunks(png: &[u8], fields: &[(&str, String)]) -> io::Result<Vec<u8>> {
    let header = png.get(..33);
    match header {
        Some(header)
            if header.starts_with(b"\x89PNG\r\n\x1a\n")
                && header.get(12..16) == Some(b"IHDR".as_slice()) => {}
        _ => return Err(io::Error::other("not a PNG")),
    }
    let mut out = Vec::with_capacity(png.len() + 64 * fields.len());
    out.extend_from_slice(&png[..33]);
    for (key, value) in fields {
        let mut data = Vec::with_capacity(key.len() + 1 + value.len());
        data.extend_from_slice(key.as_bytes());
        data.push(0);
        data.extend_from_slice(value.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(b"tEXt");
        out.extend_from_slice(&data);
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(b"tEXt");
        crc_input.extend_from_slice(&data);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    }
    out.extend_from_slice(&png[33..]);
    Ok(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_text_value(png: &[u8], key: &str) -> Option<String> {
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut at = 8;
    while at + 12 <= png.len() {
        let len = u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]) as usize;
        let kind = png.get(at + 4..at + 8)?;
        let data = png.get(at + 8..at + 8 + len)?;
        if kind == b"tEXt"
            && let Some(sep) = data.iter().position(|&b| b == 0)
            && &data[..sep] == key.as_bytes()
        {
            return Some(String::from_utf8_lossy(&data[sep + 1..]).into_owned());
        }
        if kind == b"IEND" {
            return None;
        }
        at += 12 + len;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    struct TmpDir(PathBuf);

    impl TmpDir {
        fn new(tag: &str) -> Self {
            static COUNT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "fondly-thumbs-{}-{}-{}",
                std::process::id(),
                tag,
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            TmpDir(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn read_head(path: &Path) -> Vec<u8> {
        let bytes = fs::read(path).unwrap();
        bytes[..bytes.len().min(128 * 1024)].to_vec()
    }

    fn solid(w: u32, h: u32, colour: [u8; 4]) -> Rgba {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            rgba.extend_from_slice(&colour);
        }
        (w, h, rgba)
    }

    fn pixel(image: &Rgba, x: u32, y: u32) -> [u8; 4] {
        let (w, _, rgba) = image;
        let at = ((y * w + x) as usize) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    }

    #[test]
    fn uri_escapes_every_unlisted_byte() {
        let path = PathBuf::from("/tmp/a b/it's (x)#1/é.jpg");
        assert_eq!(uri(&path), "file:///tmp/a%20b/it's%20(x)%231/%C3%A9.jpg");
        assert_eq!(uri(Path::new("/a/b.jpg")), "file:///a/b.jpg");
    }

    #[test]
    fn cache_root_uses_xdg_then_home() {
        let temp = Path::new("/tmp/fallback");
        assert_eq!(
            root_from(Some(OsStr::new("/tmp/xdg")), Some(OsStr::new("/h/k")), temp),
            PathBuf::from("/tmp/xdg/thumbnails")
        );
        assert_eq!(
            root_from(None, Some(OsStr::new("/h/k")), temp),
            PathBuf::from("/h/k/.cache/thumbnails")
        );
        // A relative value would land next to the photos, so it is ignored.
        assert_eq!(
            root_from(Some(OsStr::new("relative")), Some(OsStr::new("/h/k")), temp),
            PathBuf::from("/h/k/.cache/thumbnails")
        );
        assert_eq!(
            root_from(
                Some(OsStr::new("relative")),
                Some(OsStr::new("also/relative")),
                temp
            ),
            PathBuf::from("/tmp/fallback/thumbnails")
        );
        assert_eq!(
            root_from(
                Some(OsStr::new("")),
                Some(OsStr::new("")),
                Path::new("/tmp/other")
            ),
            PathBuf::from("/tmp/other/thumbnails")
        );
        // Never relative, whatever the environment says.
        for root in [
            root_from(Some(OsStr::new("/tmp/xdg")), None, temp),
            root_from(None, Some(OsStr::new("/h/k")), temp),
            root_from(Some(OsStr::new("rel")), None, temp),
            root_from(None, Some(OsStr::new("rel")), temp),
            root_from(None, None, temp),
        ] {
            assert!(root.is_absolute(), "{root:?} must be absolute");
        }
    }

    #[test]
    fn run_tool_kills_a_hung_child_and_deletes_its_output() {
        let tmp = TmpDir::new("tool-timeout");
        let out = tmp.path().join("out.bin");

        let mut hung = Command::new("sleep");
        hung.arg("5");
        let started = Instant::now();
        let bytes = run_tool(&mut hung, &out, Duration::from_millis(100));
        assert!(bytes.is_none(), "a killed tool has no output");
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "the limit must end the child, not wait for it"
        );
        assert!(!out.exists(), "the output file must always be deleted");

        let mut ok = Command::new("sh");
        ok.arg("-c").arg("printf hi");
        assert_eq!(
            run_tool(&mut ok, &out, TOOL_LIMIT).as_deref(),
            Some(b"hi".as_slice())
        );
        assert!(!out.exists());

        let mut failing = Command::new("sh");
        failing.arg("-c").arg("printf hi; exit 1");
        assert!(run_tool(&mut failing, &out, TOOL_LIMIT).is_none());
        assert!(!out.exists());
    }

    #[test]
    fn cache_file_is_md5_of_uri_in_the_tier_folder() {
        let root = Path::new("/c");
        let path = Path::new("/photos/a.jpg");
        let file = cache_file(root, path, Tier::XLarge);
        assert_eq!(
            file,
            PathBuf::from("/c/x-large").join(format!("{:x}.png", md5::compute(uri(path))))
        );
        assert_eq!(
            cache_file(root, path, Tier::Normal).file_name(),
            file.file_name()
        );
        assert_eq!(
            cache_file(root, path, Tier::Large).parent(),
            Some(Path::new("/c/large"))
        );
        assert_eq!(
            cache_file(root, path, Tier::XxLarge).parent(),
            Some(Path::new("/c/xx-large"))
        );
    }

    #[test]
    fn write_then_read_round_trips() {
        let tmp = TmpDir::new("roundtrip");
        let root = tmp.path();
        let photo = Path::new("/photos/one.jpg");
        let image = solid(4, 2, [10, 20, 30, 255]);
        write(root, photo, 1_700_000_000, Tier::Large, &image).unwrap();
        let got = read(root, photo, 1_700_000_000, Tier::Large).unwrap();
        assert_eq!((got.0, got.1), (4, 2));
        assert_eq!(pixel(&got, 1, 1), [10, 20, 30, 255]);
        assert_eq!(
            png_text_value(
                &fs::read(cache_file(root, photo, Tier::Large)).unwrap(),
                "Thumb::URI"
            ),
            Some(uri(photo))
        );
    }

    #[test]
    fn read_rejects_a_changed_mtime() {
        let tmp = TmpDir::new("stale");
        let root = tmp.path();
        let photo = Path::new("/photos/two.jpg");
        write(
            root,
            photo,
            1_700_000_000,
            Tier::XLarge,
            &solid(8, 8, [1, 2, 3, 255]),
        )
        .unwrap();
        assert!(read(root, photo, 1_700_000_000, Tier::XLarge).is_some());
        assert!(read(root, photo, 1_700_000_001, Tier::XLarge).is_none());
        // A smaller tier reads the larger cached file, scaled down.
        let small = read(root, photo, 1_700_000_000, Tier::Normal);
        assert_eq!(small.map(|i| (i.0, i.1)), Some((8, 8)));
    }

    #[test]
    fn read_accepts_a_newer_png_without_mtime() {
        let tmp = TmpDir::new("pcmanfm");
        let root = tmp.path();
        let photo = Path::new("/videos/clip.mp4");
        let file = cache_file(root, photo, Tier::Large);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(fixtures().join("gradient.png"), &file).unwrap();
        // 320x240 scaled into the 256 px Large box, so the mtime-less PNG is accepted and usable.
        let got = read(root, photo, 0, Tier::Large).unwrap();
        assert_eq!((got.0, got.1), (256, 192));
    }

    #[test]
    fn read_rejects_an_older_png_without_mtime() {
        let tmp = TmpDir::new("older-no-mtime");
        let root = tmp.path();
        let photo = Path::new("/photos/three.jpg");
        let file = cache_file(root, photo, Tier::Large);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(fixtures().join("gradient.png"), &file).unwrap();
        assert!(
            png_text_value(&fs::read(&file).unwrap(), "Thumb::MTime").is_none()
        );
        let png_secs = file_secs(&file).unwrap();
        // The original is newer than the mtime-less PNG, so it cannot be its thumbnail.
        assert!(read(root, photo, png_secs + 1, Tier::Large).is_none());
    }

    #[test]
    fn cache_folders_are_created_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;

        let tmp = TmpDir::new("private");
        let root = tmp.path().join("cache");
        write(
            &root,
            Path::new("/photos/four.jpg"),
            1_700_000_000,
            Tier::Normal,
            &solid(2, 2, [0, 0, 0, 255]),
        )
        .unwrap();
        assert_eq!(mode(&root), 0o700);
        assert_eq!(mode(&root.join("normal")), 0o700);

        // A folder that already exists keeps its own mode.
        let existing = tmp.path().join("existing");
        fs::create_dir_all(&existing).unwrap();
        fs::set_permissions(&existing, fs::Permissions::from_mode(0o755)).unwrap();
        write(
            &existing,
            Path::new("/photos/four.jpg"),
            1_700_000_000,
            Tier::Large,
            &solid(2, 2, [0, 0, 0, 255]),
        )
        .unwrap();
        assert_eq!(mode(&existing), 0o755);
        assert_eq!(mode(&existing.join("large")), 0o700);
    }

    #[test]
    fn orientation6_decodes_upright() {
        let path = fixtures().join("orientation6.jpg");
        let bytes = fs::read(&path).unwrap();
        let got = decode(&path, &bytes, 512).unwrap();
        assert_eq!((got.0, got.1), (32, 64));
        // Upright: red on top, blue below.
        let top = pixel(&got, 16, 4);
        let bottom = pixel(&got, 16, 59);
        assert!(top[0] > 180 && top[2] < 80, "top {top:?}");
        assert!(bottom[2] > 180 && bottom[0] < 80, "bottom {bottom:?}");
    }

    #[test]
    fn folder_name_ending_in_space_round_trips() {
        let tmp = TmpDir::new("space");
        let root = tmp.path();
        let dir = root.join("Spring Trip ");
        fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("a b.jpg");
        fs::copy(fixtures().join("gradient.jpg"), &photo).unwrap();
        write(
            root,
            &photo,
            1_700_000_000,
            Tier::Normal,
            &solid(6, 6, [9, 9, 9, 255]),
        )
        .unwrap();
        assert!(uri(&photo).contains("Spring%20Trip%20/a%20b.jpg"));
        let got = read(root, &photo, 1_700_000_000, Tier::Normal);
        assert_eq!(got.map(|i| (i.0, i.1)), Some((6, 6)));
    }

    #[test]
    fn heic_named_jpg_decodes() {
        let path = fixtures().join("heic-named.jpg");
        let bytes = fs::read(&path).unwrap();
        assert!(is_heic(&bytes));
        let got = decode(&path, &bytes, 512).unwrap();
        assert_eq!((got.0, got.1), (320, 240));
        let got = decode(&path, &bytes, 2048).unwrap();
        assert_eq!((got.0, got.1), (320, 240));
    }

    #[test]
    fn video_frame_takes_the_halfway_frame() {
        let path = fixtures().join("one-keyframe.mp4");
        let got = video_frame(&path, 64).unwrap();
        let centre = pixel(&got, got.0 / 2, got.1 / 2);
        assert!(
            centre[1] > 90 && centre[0] < 60 && centre[2] < 60,
            "halfway frame should be green, got {centre:?}"
        );
    }

    #[test]
    fn video_frame_never_enlarges_a_small_video() {
        let path = fixtures().join("one-keyframe.mp4");
        // 320x180, so a 64 and a 128 box shrink it and 8192 must leave it alone.
        let small = video_frame(&path, 64).unwrap();
        assert_eq!((small.0, small.1), (64, 36));
        let medium = video_frame(&path, 128).unwrap();
        assert_eq!(medium.0.max(medium.1), 128);
        let huge = video_frame(&path, 8192).unwrap();
        assert_eq!((huge.0, huge.1), (320, 180), "8192 must not enlarge it");
    }

    #[test]
    fn ffmpeg_open_never_enlarges_a_damaged_photo() {
        let path = fixtures().join("truncated.jpg");
        // 640x480: ffmpeg must open it without the 8192 box blowing it up.
        let huge = ffmpeg_open(&path, 8192).expect("ffmpeg opens the damaged photo");
        assert_eq!((huge.0, huge.1), (640, 480), "8192 must not enlarge it");
        let small = ffmpeg_open(&path, 128).expect("ffmpeg opens the damaged photo");
        assert_eq!(small.0.max(small.1), 128);
        // The same through the public decoder that picks ffmpeg for these two files.
        let bytes = fs::read(&path).unwrap();
        let got = decode(&path, &bytes, 8192).unwrap();
        assert_eq!((got.0, got.1), (640, 480));
    }

    #[test]
    fn quick_on_embedded_preview_is_blue_and_upright() {
        let path = fixtures().join("embedded-preview.jpg");
        let got = quick(&path, &read_head(&path)).unwrap();
        assert_eq!((got.0, got.1), (120, 160));
        let centre = pixel(&got, 60, 80);
        assert!(centre[2] > 150 && centre[0] < 80, "preview {centre:?}");
    }

    #[test]
    fn quick_on_gradient_is_none() {
        let path = fixtures().join("gradient.jpg");
        assert!(quick(&path, &read_head(&path)).is_none());
    }

    #[test]
    fn zero_byte_file_is_err() {
        let path = fixtures().join("empty.jpg");
        let bytes = fs::read(&path).unwrap();
        let err = decode(&path, &bytes, 512).unwrap_err();
        assert!(err.contains("empty file"), "message {err:?}");
    }
}
