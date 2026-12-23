//! Background reading, decoding and caching. Card S4.
use crate::state::State;
use crate::thumbs::{self, Rgba};
use crate::types::{Entry, Kind, Screen, Slot, SlotKey, Tier, Want};
use rune::{AppHandle, Pixels};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, Read};
use std::ops::Range;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex, Once};
use std::thread::JoinHandle;
use std::time::{Duration, UNIX_EPOCH};

#[derive(Clone, PartialEq, Debug)]
pub struct Job {
    pub path: Arc<Path>,
    pub mtime: i64,
    pub kind: Kind,
    pub want: Want,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    Made,
    Cached,
    /// A 0-byte file.
    Empty,
    NoPreview(String),
}

/// The first bytes of a photo, enough for its stored preview and EXIF.
const HEAD_BYTES: u64 = 128 * 1024;
/// How long a queue worker waits for work before checking `stop` again.
const POLL: Duration = Duration::from_millis(20);
/// Off-screen grid slots kept in memory, in bytes.
pub(crate) const BUDGET_BYTES: u64 = 32 * 1024 * 1024;
const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp"];
const VIDEO_EXT: &[&str] = &["mp4", "mov", "mkv", "webm", "m4v"];

fn media_kind(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_str()?;
    let ext = name.rsplit_once('.')?.1;
    if IMAGE_EXT.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        Some(Kind::Image)
    } else if VIDEO_EXT.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
        Some(Kind::Video)
    } else {
        None
    }
}

/// Box-filter downscale so the longest side is `max_side`.
fn downscale(max_side: u32, (w, h, rgba): Rgba) -> Rgba {
    if max_side == 0 || w.max(h) <= max_side {
        return (w, h, rgba);
    }
    let ratio = max_side as f64 / w.max(h) as f64;
    let dw = ((w as f64 * ratio).round() as u32).max(1);
    let dh = ((h as f64 * ratio).round() as u32).max(1);
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for y in 0..dh as usize {
        let y0 = y * h as usize / dh as usize;
        let y1 = (((y + 1) * h as usize) / dh as usize).max(y0 + 1);
        for x in 0..dw as usize {
            let x0 = x * w as usize / dw as usize;
            let x1 = (((x + 1) * w as usize) / dw as usize).max(x0 + 1);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for sy in y0..y1.min(h as usize) {
                for sx in x0..x1.min(w as usize) {
                    let at = (sy * w as usize + sx) * 4;
                    for c in 0..4 {
                        sum[c] += u64::from(rgba[at + c]);
                    }
                    count += 1;
                }
            }
            let at = (y * dw as usize + x) * 4;
            let n = count.max(1);
            for c in 0..4 {
                out[at + c] = (sum[c] / n) as u8;
            }
        }
    }
    (dw, dh, out)
}

/// Bytes a ready slot holds (`w * h * 4`).
fn slot_bytes(slot: &Slot) -> u64 {
    match slot {
        Slot::Ready(pixels) => {
            let (w, h) = pixels.size();
            u64::from(w) * u64::from(h) * 4
        }
        Slot::Failed(_) => 0,
    }
}

/// Bytes held by ready slots whose entry is outside `visible`, for the grid's look-ahead cap.
pub(crate) fn offscreen_bytes(
    slots: &HashMap<SlotKey, Slot>,
    entries: &[Entry],
    visible: Range<usize>,
) -> u64 {
    let end = visible.end.min(entries.len());
    let start = visible.start.min(end);
    let keep: HashSet<&Path> = entries[start..end].iter().map(|e| &*e.path).collect();
    slots
        .iter()
        .filter(|((path, _), _)| !keep.contains(&**path))
        .map(|(_, slot)| slot_bytes(slot))
        .sum()
}

/// Off-screen grid slots to drop so at most `budget` bytes stay. Farthest from `visible` first.
/// `sized` is every grid slot with its byte cost (`slot_bytes`), so the policy needs no GPU.
fn eviction_targets(
    entries: &[Entry],
    visible: Range<usize>,
    protect: &[Arc<Path>],
    budget: u64,
    sized: &[(SlotKey, u64)],
) -> Vec<SlotKey> {
    let end = visible.end.min(entries.len());
    let start = visible.start.min(end);
    let keep: HashSet<&Path> = entries[start..end]
        .iter()
        .map(|e| &*e.path)
        .chain(protect.iter().map(|p| &**p))
        .collect();
    let index: HashMap<&Path, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (&*e.path, i))
        .collect();
    let mut total = 0u64;
    let mut far: Vec<(usize, u64, SlotKey)> = Vec::new();
    for (key, bytes) in sized {
        if keep.contains(&*key.0) {
            continue;
        }
        total += bytes;
        let distance = match index.get(&*key.0) {
            Some(&i) if i < start => start - i,
            Some(&i) => i + 1 - end,
            None => usize::MAX,
        };
        far.push((distance, *bytes, key.clone()));
    }
    if total <= budget {
        return Vec::new();
    }
    far.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut out = Vec::new();
    for (_, bytes, key) in far {
        if total <= budget {
            break;
        }
        total = total.saturating_sub(bytes);
        out.push(key);
    }
    out
}

/// Waiting photo jobs, split so videos never hold up a photo.
#[derive(Default)]
struct Queues {
    photos: VecDeque<Job>,
    videos: VecDeque<Job>,
    /// Folder jobs, run before any queued photo.
    folders: VecDeque<Job>,
}

impl Queues {
    /// Swaps the whole queue. A not-yet-started job absent from `jobs` is dropped.
    fn replace(&mut self, jobs: Vec<Job>) {
        self.photos.clear();
        self.videos.clear();
        self.folders.clear();
        for job in jobs {
            match job.kind {
                Kind::Image => self.photos.push_back(job),
                Kind::Video => self.videos.push_back(job),
                Kind::Folder => self.folders.push_back(job),
                Kind::Other => {}
            }
        }
    }

    fn pending(&self) -> usize {
        self.photos.len() + self.videos.len() + self.folders.len()
    }
}

type ReadHead = Arc<dyn Fn(&Path) -> io::Result<Vec<u8>> + Send + Sync>;
type ReadAll = Arc<dyn Fn(&Path) -> io::Result<Vec<u8>> + Send + Sync>;
type Quick = Arc<dyn Fn(&Path, &[u8]) -> Option<Rgba> + Send + Sync>;
type Decode = Arc<dyn Fn(&Path, &[u8], u32) -> Result<Rgba, String> + Send + Sync>;
type Video = Arc<dyn Fn(&Path, u32) -> Result<Rgba, String> + Send + Sync>;
type CacheRead = Arc<dyn Fn(&Path, i64, Tier) -> Option<Rgba> + Send + Sync>;
type CacheWrite = Arc<dyn Fn(&Path, i64, Tier, &Rgba) -> io::Result<()> + Send + Sync>;

/// Every file and folder operation, injectable so the scheduler can be tested headless.
#[derive(Clone)]
struct Ops {
    cache: PathBuf,
    read_head: ReadHead,
    read_all: ReadAll,
    quick: Quick,
    decode: Decode,
    video: Video,
    cache_read: CacheRead,
    cache_write: CacheWrite,
}

impl Ops {
    fn real() -> Self {
        Ops::real_with_cache(thumbs::cache_root())
    }

    fn real_with_cache(cache: PathBuf) -> Self {
        let head_cache = cache.clone();
        let write_cache = cache.clone();
        Ops {
            cache,
            read_head: Arc::new(|path| {
                let file = fs::File::open(path)?;
                let mut head = Vec::new();
                file.take(HEAD_BYTES).read_to_end(&mut head)?;
                Ok(head)
            }),
            read_all: Arc::new(|path: &Path| fs::read(path)),
            quick: Arc::new(thumbs::quick),
            decode: Arc::new(thumbs::decode),
            video: Arc::new(thumbs::video_frame),
            cache_read: Arc::new(move |path, mtime, tier| {
                thumbs::read(&head_cache, path, mtime, tier)
            }),
            cache_write: Arc::new(move |path, mtime, tier, image| {
                thumbs::write(&write_cache, path, mtime, tier, image)
            }),
        }
    }
}

/// What a worker delivered, for the UI thread to store.
pub(crate) enum Delivery {
    Ready(Arc<Path>, Want, Rgba),
    Failed(Arc<Path>, Want, Arc<str>),
}

type Sink = Arc<dyn Fn(Delivery) + Send + Sync>;

/// Breadth-first walk over media files, skipping dot entries, symlinks and other filesystems.
struct Walk {
    root_dev: Option<u64>,
    folders: VecDeque<PathBuf>,
    files: VecDeque<PathBuf>,
    max_folders: usize,
    visited: usize,
}

impl Walk {
    /// Compares devices against `dir`, the folder being walked. `root` is only the cache root.
    fn new(dir: &Path, max_folders: usize) -> Self {
        Walk {
            root_dev: fs::metadata(dir).ok().map(|m| m.dev()),
            folders: VecDeque::from([dir.to_path_buf()]),
            files: VecDeque::new(),
            max_folders,
            visited: 0,
        }
    }

    fn fill_files(&mut self, dir: &Path) -> bool {
        let Ok(read) = fs::read_dir(dir) else {
            return false;
        };
        let mut files = Vec::new();
        for item in read.flatten() {
            let name = item.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = item.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = item.path();
            if kind.is_dir() {
                let same_fs = self.root_dev.is_none()
                    || item.metadata().ok().map(|m| m.dev()) == self.root_dev;
                if same_fs {
                    self.folders.push_back(path);
                }
            } else if kind.is_file() && media_kind(&path).is_some() {
                files.push(path);
            }
        }
        files.sort();
        self.files.extend(files);
        true
    }
}

impl Iterator for Walk {
    type Item = PathBuf;

    fn next(&mut self) -> Option<PathBuf> {
        loop {
            if let Some(file) = self.files.pop_front() {
                return Some(file);
            }
            if self.visited >= self.max_folders {
                self.folders.clear();
                return None;
            }
            let dir = self.folders.pop_front()?;
            self.visited += 1;
            self.fill_files(&dir);
        }
    }
}

fn log_write_failure(error: &io::Error) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| eprintln!("fondly: thumbnail cache write failed: {error}"));
}

/// Writes one tier, logging the first failure only and returning why it failed.
fn write_tier(ops: &Ops, path: &Path, mtime: i64, tier: Tier, image: &Rgba) -> Result<(), String> {
    (ops.cache_write)(path, mtime, tier, image).map_err(|error| {
        log_write_failure(&error);
        format!(
            "{}: cannot write the {} px thumbnail cache file: {error}",
            path.display(),
            tier as u32
        )
    })
}

/// Writes the 512 px Fondly thumbnail and the 256 px one pcmanfm reads, plus the
/// 1024 px file when a XxLarge preview was requested.
fn write_cache(ops: &Ops, path: &Path, mtime: i64, image: &Rgba, tier: Tier) -> Result<(), String> {
    if tier == Tier::XxLarge {
        write_tier(ops, path, mtime, Tier::XxLarge, image)?;
    }
    write_tier(
        ops,
        path,
        mtime,
        Tier::XLarge,
        &downscale(Tier::XLarge as u32, image.clone()),
    )?;
    write_tier(
        ops,
        path,
        mtime,
        Tier::Large,
        &downscale(Tier::Large as u32, image.clone()),
    )
}

fn write_cache_both(ops: &Ops, path: &Path, mtime: i64, image: &Rgba) -> Result<(), String> {
    write_cache(ops, path, mtime, image, Tier::XLarge)
}

/// Cached failures, by path and mtime. Kept until exit so a broken file is tried once.
type Failures = Mutex<HashMap<(PathBuf, i64), Arc<str>>>;

enum Planned {
    Done(Outcome),
    Work { mtime: i64, kind: Kind },
}

fn mtime_of(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn remembered(failures: Option<&Failures>, path: &Path, mtime: i64) -> Option<Arc<str>> {
    failures?
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(path.to_path_buf(), mtime))
        .cloned()
}

fn remember(failures: Option<&Failures>, path: &Path, mtime: i64, why: &str) -> Arc<str> {
    let why: Arc<str> = Arc::from(why);
    if let Some(failures) = failures {
        failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((path.to_path_buf(), mtime), why.clone());
    }
    why
}

/// Cheap checks before any reading: empty, already cached, or already failed.
fn plan_file(ops: &Ops, path: &Path, failures: Option<&Failures>) -> Planned {
    let Ok(meta) = fs::metadata(path) else {
        return Planned::Done(Outcome::NoPreview(format!(
            "{}: cannot read",
            path.display()
        )));
    };
    if meta.len() == 0 {
        return Planned::Done(Outcome::Empty);
    }
    let mtime = mtime_of(&meta);
    if let Some(why) = remembered(failures, path, mtime) {
        return Planned::Done(Outcome::NoPreview(why.to_string()));
    }
    let xlarge = thumbs::cache_file(&ops.cache, path, Tier::XLarge);
    let large = thumbs::cache_file(&ops.cache, path, Tier::Large);
    if cache_current(&xlarge, mtime) && cache_current(&large, mtime) {
        return Planned::Done(Outcome::Cached);
    }
    Planned::Work {
        mtime,
        kind: media_kind(path).unwrap_or(Kind::Image),
    }
}

/// A cache file is current when it was written at or after the source's mtime.
fn cache_current(file: &Path, mtime: i64) -> bool {
    fs::metadata(file)
        .ok()
        .map(|meta| mtime_of(&meta) >= mtime)
        .unwrap_or(false)
}

/// Photo decoder threads: `min(cores - 2, 6)`, at least one.
fn photo_decoders() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .saturating_sub(2)
        .clamp(1, 6)
}

/// One file's finished work: writes both cache sizes, or reports why not.
fn finish_work(ops: &Ops, path: &Path, mtime: i64, image: Result<Rgba, String>) -> Outcome {
    let image = match image {
        Ok(image) => image,
        Err(why) => return Outcome::NoPreview(why),
    };
    match write_cache_both(ops, path, mtime, &image) {
        Ok(()) => Outcome::Made,
        Err(why) => Outcome::NoPreview(why),
    }
}

/// Three video workers and a photo reader feeding a few decoders, with bounded queues
/// between them. Calls `on_file` once per file and stops as soon as it returns false.
fn cache_tree_run(
    ops: &Ops,
    dir: &Path,
    max_folders: usize,
    failures: Option<&Failures>,
    on_file: &(dyn Fn(&Path, Outcome) -> bool + Sync),
) {
    let stop = AtomicBool::new(false);
    let cb_lock = Mutex::new(());
    let emit = |path: &Path, outcome: Outcome| -> bool {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        let _guard = cb_lock.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return false;
        }
        let go = on_file(path, outcome);
        if !go {
            stop.store(true, Ordering::Release);
        }
        go
    };
    let decoders = photo_decoders();
    let (video_tx, video_rx) = std::sync::mpsc::sync_channel::<(PathBuf, i64)>(3 * 2);
    let (photo_tx, photo_rx) = std::sync::mpsc::sync_channel::<(PathBuf, i64)>(decoders * 2);
    let (decode_tx, decode_rx) =
        std::sync::mpsc::sync_channel::<(PathBuf, i64, Result<Vec<u8>, String>)>(decoders * 2);

    std::thread::scope(|scope| {
        {
            // Only the workers own receivers, so the walker's sends fail once they all exit.
            let video_rx = Arc::new(Mutex::new(video_rx));
            let decode_rx = Arc::new(Mutex::new(decode_rx));
            let stop = &stop;
            for _ in 0..3 {
                let ops = ops.clone();
                let rx = video_rx.clone();
                let emit = &emit;

                scope.spawn(move || {
                    loop {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let msg = {
                            let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                            guard.recv_timeout(POLL)
                        };
                        let (path, mtime) = match msg {
                            Ok(pair) => pair,
                            Err(RecvTimeoutError::Timeout) => continue,
                            Err(RecvTimeoutError::Disconnected) => break,
                        };
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let outcome = finish_work(
                            &ops,
                            &path,
                            mtime,
                            (ops.video)(&path, Tier::XLarge as u32),
                        );
                        if let Outcome::NoPreview(why) = &outcome {
                            remember(failures, &path, mtime, why);
                        }
                        if !emit(&path, outcome) {
                            break;
                        }
                    }
                });
            }
            {
                let ops = ops.clone();
                scope.spawn(move || {
                    loop {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let Ok((path, mtime)) = photo_rx.recv() else {
                            break;
                        };
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let bytes = (ops.read_all)(&path)
                            .map_err(|error| format!("{}: {error}", path.display()));
                        if decode_tx.send((path, mtime, bytes)).is_err() {
                            break;
                        }
                    }
                });
            }
            for _ in 0..decoders {
                let ops = ops.clone();
                let rx = decode_rx.clone();
                let emit = &emit;

                scope.spawn(move || {
                    loop {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let msg = {
                            let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                            guard.recv_timeout(POLL)
                        };
                        let (path, mtime, bytes) = match msg {
                            Ok(triple) => triple,
                            Err(RecvTimeoutError::Timeout) => continue,
                            Err(RecvTimeoutError::Disconnected) => break,
                        };
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        let image = match bytes {
                            Ok(bytes) => (ops.decode)(&path, &bytes, Tier::XLarge as u32),
                            Err(why) => Err(why),
                        };
                        let outcome = finish_work(&ops, &path, mtime, image);
                        if let Outcome::NoPreview(why) = &outcome {
                            remember(failures, &path, mtime, why);
                        }
                        if !emit(&path, outcome) {
                            break;
                        }
                    }
                });
            }
        }
        for file in Walk::new(dir, max_folders) {
            if stop.load(Ordering::Acquire) {
                break;
            }
            match plan_file(ops, &file, failures) {
                Planned::Done(outcome) => {
                    if !emit(&file, outcome) {
                        break;
                    }
                }
                Planned::Work { mtime, kind } => {
                    let sent = match kind {
                        Kind::Video => video_tx.send((file, mtime)).is_ok(),
                        Kind::Image => photo_tx.send((file, mtime)).is_ok(),
                        // `Walk` yields files only
                        Kind::Folder | Kind::Other => false,
                    };
                    if !sent {
                        break;
                    }
                }
            }
        }
        drop(video_tx);
        drop(photo_tx);
    });
}

/// Caches every photo and video in `dir`, and in its subfolders if `max_folders` allows more than one.
/// Calls `on_file` after each file and stops when it returns false.
pub fn cache_tree(
    root: &Path,
    dir: &Path,
    max_folders: usize,
    on_file: &(dyn Fn(&Path, Outcome) -> bool + Sync),
) {
    let ops = Ops::real_with_cache(root.to_path_buf());
    cache_tree_run(&ops, dir, max_folders, None, on_file);
}

#[derive(Default)]
struct Inner {
    q: Queues,
    /// Thumbnail head reads, all drained before a thumbnail's whole-file read.
    heads: VecDeque<ReadTask>,
    /// Whole-file reads: viewer originals first by order, otherwise after every head.
    wholes: VecDeque<ReadTask>,
    decodes: VecDeque<DecodeTask>,
    /// Jobs popped and not yet finished.
    running: usize,
    /// Every popped job still in a read, decode, or the worker itself.
    in_flight: HashSet<(Arc<Path>, Want)>,
    /// Every job the latest `replace` asked for, by (path, want).
    wanted: HashSet<(Arc<Path>, Want)>,
    /// The latest `replace` order, by (path, want), for prioritising reads.
    orders: HashMap<(Arc<Path>, Want), usize>,
    /// Photo jobs popped for intake but not yet queued or delivered.
    intaking: usize,
    fill: Option<FillReq>,
    epoch: u64,
}

impl Inner {
    /// `fill` caches one file only when `replace` left nothing pending or running.
    fn fill_can_run(&self) -> bool {
        self.q.pending() == 0
            && self.heads.is_empty()
            && self.wholes.is_empty()
            && self.decodes.is_empty()
            && self.running == 0
    }

    /// The next read to run: previews before whole photos, and a viewer original at the
    /// front of the queue before the grid heads behind it. `None` means wait.
    fn pop_read(&mut self) -> Option<ReadTask> {
        let heads_empty = self.heads.is_empty();
        let take_whole = match self.wholes.front() {
            None => false,
            Some(whole) => {
                let viewer =
                    matches!(whole, ReadTask::Whole(job) if matches!(job.want, Want::Px(_)));
                if viewer {
                    let whole_order = self.order_of(whole);
                    heads_empty
                        || self
                            .heads
                            .front()
                            .is_some_and(|head| self.order_of(head) > whole_order)
                } else {
                    // Every queued preview, including ones still being taken from the
                    // photo queue, must read its head first.
                    heads_empty && self.q.photos.is_empty() && self.intaking == 0
                }
            }
        };
        if take_whole {
            return self.wholes.pop_front();
        }
        self.heads.pop_front()
    }

    fn order_of(&self, task: &ReadTask) -> usize {
        self.orders.get(&task.key()).copied().unwrap_or(usize::MAX)
    }

    /// Swaps the whole queue. Jobs already running finish; queued reads and decodes absent
    /// from `jobs` are dropped. Anything kept follows the new queue's order, and jobs
    /// already in flight are not queued again.
    fn replace(&mut self, jobs: Vec<Job>) {
        let mut order: HashMap<(Arc<Path>, Want), usize> = HashMap::new();
        let mut fresh = Vec::new();
        let mut seen: HashSet<(Arc<Path>, Want)> = HashSet::new();
        for (index, job) in jobs.into_iter().enumerate() {
            let key = (job.path.clone(), job.want);
            if !seen.insert(key.clone()) {
                continue;
            }
            order.entry(key.clone()).or_insert(index);
            if !self.in_flight.contains(&key) {
                fresh.push(job);
            }
        }
        self.q.replace(fresh);
        self.wanted = order.keys().cloned().collect();
        self.orders = order.clone();

        let mut dropped: HashSet<(Arc<Path>, Want)> = HashSet::new();
        let mut kept_heads: Vec<ReadTask> = Vec::new();
        let mut kept_wholes: Vec<ReadTask> = Vec::new();
        let reads: Vec<ReadTask> = std::mem::take(&mut self.heads)
            .into_iter()
            .chain(std::mem::take(&mut self.wholes))
            .collect();
        for task in reads {
            let key = task.key();
            if !order.contains_key(&key) {
                dropped.insert(key);
                continue;
            }
            match task {
                ReadTask::Head(_) => kept_heads.push(task),
                ReadTask::Whole(_) => kept_wholes.push(task),
            }
        }
        kept_heads.sort_by_key(|task| order.get(&task.key()).copied().unwrap_or(usize::MAX));
        kept_wholes.sort_by_key(|task| order.get(&task.key()).copied().unwrap_or(usize::MAX));
        self.heads = kept_heads.into();
        self.wholes = kept_wholes.into();

        let decodes = std::mem::take(&mut self.decodes);
        let mut kept_decodes: Vec<DecodeTask> = Vec::new();
        for task in decodes {
            let key = task.key();
            if order.contains_key(&key) {
                kept_decodes.push(task);
            } else {
                dropped.insert(key);
            }
        }
        kept_decodes.sort_by_key(|task| order.get(&task.key()).copied().unwrap_or(usize::MAX));
        self.decodes = kept_decodes.into();

        for key in &dropped {
            self.in_flight.remove(key);
        }
        self.running = self.running.saturating_sub(dropped.len());
    }
}

enum ReadTask {
    Head(Job),
    Whole(Job),
}

impl ReadTask {
    fn key(&self) -> (Arc<Path>, Want) {
        match self {
            ReadTask::Head(job) | ReadTask::Whole(job) => (job.path.clone(), job.want),
        }
    }
}

enum DecodeTask {
    Quick {
        job: Job,
        head: Vec<u8>,
    },
    Whole {
        job: Job,
        bytes: Result<Vec<u8>, String>,
    },
}

impl DecodeTask {
    fn key(&self) -> (Arc<Path>, Want) {
        match self {
            DecodeTask::Quick { job, .. } | DecodeTask::Whole { job, .. } => {
                (job.path.clone(), job.want)
            }
        }
    }
}

#[derive(Clone)]
struct FillReq {
    dir: PathBuf,
    deep: bool,
    epoch: u64,
}

struct Shared {
    ops: Ops,
    sink: Sink,
    inner: Mutex<Inner>,
    cv: Condvar,
    stop: AtomicBool,
    failed: Arc<Failures>,
    /// Decoder threads; the reader pauses when this many are backed up.
    decoders: usize,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push_read(&self, task: ReadTask) {
        let key = task.key();
        let mut inner = self.lock();
        if !inner.wanted.contains(&key) {
            if inner.in_flight.remove(&key) {
                inner.running = inner.running.saturating_sub(1);
            }
            drop(inner);
            self.cv.notify_all();
            return;
        }
        match task {
            ReadTask::Head(_) => inner.heads.push_back(task),
            ReadTask::Whole(_) => inner.wholes.push_back(task),
        }
        drop(inner);
        self.cv.notify_all();
    }

    /// One photo left intake, so the reader may consider whole reads again.
    fn intake_done(&self) {
        let mut inner = self.lock();
        inner.intaking = inner.intaking.saturating_sub(1);
        drop(inner);
        self.cv.notify_all();
    }

    fn push_decode(&self, task: DecodeTask) {
        let key = task.key();
        let mut inner = self.lock();
        if !inner.wanted.contains(&key) {
            if inner.in_flight.remove(&key) {
                inner.running = inner.running.saturating_sub(1);
            }
            drop(inner);
            self.cv.notify_all();
            return;
        }
        inner.decodes.push_back(task);
        drop(inner);
        self.cv.notify_all();
    }

    fn failure(&self, job: &Job) -> Option<Arc<str>> {
        self.failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(job.path.to_path_buf(), job.mtime))
            .cloned()
    }

    fn remember_failure(&self, job: &Job, why: String) -> Arc<str> {
        let why: Arc<str> = Arc::from(why);
        self.failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((job.path.to_path_buf(), job.mtime), why.clone());
        why
    }

    fn failed(&self, job: Job, why: Arc<str>) {
        let want = job.want;
        let path = job.path.clone();
        self.done(Delivery::Failed(path, want, why));
    }

    fn deliver(&self, delivery: Delivery) {
        (self.sink)(delivery);
    }

    fn finish(&self, path: Arc<Path>, want: Want) {
        let mut inner = self.lock();
        inner.in_flight.remove(&(path, want));
        inner.running = inner.running.saturating_sub(1);
        drop(inner);
        self.cv.notify_all();
    }

    fn done(&self, delivery: Delivery) {
        let key = match &delivery {
            Delivery::Ready(path, want, _) | Delivery::Failed(path, want, _) => {
                (path.clone(), *want)
            }
        };
        self.finish(key.0, key.1);
        self.deliver(delivery);
    }
}

fn decode_side(want: Want) -> u32 {
    match want {
        Want::Thumb(tier) => (tier as u32).max(Tier::XLarge as u32),
        Want::Px(px) => px.clamp(1, 8192),
    }
}

/// The mosaic for `dir` at `side` pixels. `cached` reads a file's thumbnail from the cache and
/// `fallback` reads its stored preview. `Err` carries the tile's reason.
pub fn folder_thumbnail(
    dir: &Path,
    side: u32,
    cached: &dyn Fn(&Path, i64, Tier) -> Option<Rgba>,
    fallback: &dyn Fn(&Path) -> Option<Rgba>,
) -> Result<Rgba, String> {
    let (folders, mut files) = crate::fsmodel::list(dir, crate::types::Sort::DateDesc)
        .map_err(|error| format!("{}: {error}", dir.display()))?;
    if files.is_empty()
        && let Some(first) = folders.first()
    {
        files = crate::fsmodel::list(first, crate::types::Sort::DateDesc)
            .map_err(|error| format!("{}: {error}", first.display()))?
            .1;
    }
    let mut samples = Vec::new();
    let tiers: &[Tier] = if side >= Tier::XLarge as u32 {
        &[Tier::XxLarge, Tier::XLarge, Tier::Large]
    } else {
        &[Tier::XLarge, Tier::Large]
    };
    for index in crate::mosaic::pick(files.len(), crate::mosaic::MAX_SAMPLES) {
        let entry = &files[index];
        let image = tiers
            .iter()
            .find_map(|tier| cached(&entry.path, entry.mtime, *tier))
            .or_else(|| fallback(&entry.path));
        if let Some(image) = image {
            samples.push(image);
        }
    }
    crate::mosaic::compose(&samples, crate::mosaic::seed(dir), side)
        .ok_or_else(|| "No photos".to_string())
}

fn run_folder(shared: &Arc<Shared>, job: Job) {
    if let Some(why) = shared.failure(&job) {
        shared.failed(job, why);
        return;
    }
    let side = decode_side(job.want).min(1024);
    let ops = shared.ops.clone();
    let image = folder_thumbnail(
        &job.path,
        side,
        &|path, mtime, tier| (ops.cache_read)(path, mtime, tier),
        &|path| {
            (ops.read_head)(path)
                .ok()
                .and_then(|head| (ops.quick)(path, &head))
        },
    );
    match image {
        Ok(image) => shared.done(Delivery::Ready(job.path.clone(), job.want, image)),
        Err(why) => {
            let why = shared.remember_failure(&job, why);
            shared.failed(job, why)
        }
    }
}

fn run_quick(shared: &Arc<Shared>, job: Job, head: Vec<u8>) {
    if let Some(image) = (shared.ops.quick)(&job.path, &head) {
        shared.deliver(Delivery::Ready(
            job.path.clone(),
            Want::Thumb(Tier::Normal),
            image,
        ));
    }
    shared.push_read(ReadTask::Whole(job));
}

fn run_whole(shared: &Arc<Shared>, job: Job, bytes: Result<Vec<u8>, String>) {
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(why) => {
            let why = shared.remember_failure(&job, why);
            shared.failed(job, why);
            return;
        }
    };
    let side = decode_side(job.want);
    let image = match (shared.ops.decode)(&job.path, &bytes, side) {
        Ok(image) => image,
        Err(why) => {
            let why = shared.remember_failure(&job, why);
            shared.failed(job, why);
            return;
        }
    };
    if let Want::Thumb(tier) = job.want {
        let shown = downscale(tier as u32, image.clone());
        shared.deliver(Delivery::Ready(job.path.clone(), job.want, shown));
        let _ = write_cache(&shared.ops, &job.path, job.mtime, &image, tier);
        shared.finish(job.path.clone(), job.want);
    } else {
        shared.finish(job.path.clone(), job.want);
        shared.deliver(Delivery::Ready(job.path, job.want, image));
    }
}

fn run_intake(shared: &Arc<Shared>, job: Job) {
    if let Some(why) = shared.failure(&job) {
        shared.failed(job, why);
        shared.intake_done();
        return;
    }
    if let Want::Thumb(tier) = job.want
        && let Some(image) = (shared.ops.cache_read)(&job.path, job.mtime, tier)
    {
        shared.done(Delivery::Ready(job.path.clone(), job.want, image));
        shared.intake_done();
        return;
    }
    let task = match job.want {
        Want::Thumb(_) => ReadTask::Head(job),
        Want::Px(_) => ReadTask::Whole(job),
    };
    shared.push_read(task);
    shared.intake_done();
}

fn run_video(shared: &Arc<Shared>, job: Job) {
    if let Some(why) = shared.failure(&job) {
        shared.failed(job, why);
        return;
    }
    if let Want::Thumb(tier) = job.want
        && let Some(image) = (shared.ops.cache_read)(&job.path, job.mtime, tier)
    {
        shared.done(Delivery::Ready(job.path.clone(), job.want, image));
        return;
    }
    let side = decode_side(job.want);
    let image = match (shared.ops.video)(&job.path, side) {
        Ok(image) => image,
        Err(why) => {
            let why = shared.remember_failure(&job, why);
            shared.failed(job, why);
            return;
        }
    };
    if let Want::Thumb(tier) = job.want {
        let shown = downscale(tier as u32, image.clone());
        shared.deliver(Delivery::Ready(job.path.clone(), job.want, shown));
        let _ = write_cache(&shared.ops, &job.path, job.mtime, &image, tier);
        shared.finish(job.path.clone(), job.want);
    } else {
        shared.finish(job.path.clone(), job.want);
        shared.deliver(Delivery::Ready(job.path, job.want, image));
    }
}

fn reader_loop(shared: Arc<Shared>) {
    loop {
        let task = {
            let mut inner = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                // Do not pile whole files in front of busy decoders.
                if inner.decodes.len() > 2 * shared.decoders {
                    inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                if let Some(task) = inner.pop_read() {
                    break task;
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        match task {
            ReadTask::Head(job) => match (shared.ops.read_head)(&job.path) {
                Ok(head) => shared.push_decode(DecodeTask::Quick { job, head }),
                Err(error) => {
                    let why =
                        shared.remember_failure(&job, format!("{}: {error}", job.path.display()));
                    shared.failed(job, why);
                }
            },
            ReadTask::Whole(job) => {
                let bytes = (shared.ops.read_all)(&job.path)
                    .map_err(|error| format!("{}: {error}", job.path.display()));
                shared.push_decode(DecodeTask::Whole { job, bytes });
            }
        }
    }
}

enum Unit {
    Decode(DecodeTask),
    Intake(Job),
    Folder(Job),
}

fn decoder_loop(shared: Arc<Shared>) {
    loop {
        let unit = {
            let mut inner = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                // Previews decode first, then a new photo's head is read, and only then a
                // whole file: every waiting preview gets its head read before big decodes.
                if let Some(index) = inner
                    .decodes
                    .iter()
                    .position(|task| matches!(task, DecodeTask::Quick { .. }))
                {
                    break Unit::Decode(inner.decodes.remove(index).unwrap());
                }
                if let Some(job) = inner.q.folders.pop_front() {
                    inner.running += 1;
                    inner.in_flight.insert((job.path.clone(), job.want));
                    break Unit::Folder(job);
                }
                if let Some(job) = inner.q.photos.pop_front() {
                    inner.running += 1;
                    inner.in_flight.insert((job.path.clone(), job.want));
                    inner.intaking += 1;
                    break Unit::Intake(job);
                }
                if let Some(task) = inner.decodes.pop_front() {
                    break Unit::Decode(task);
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        // A decode left the queue, so the reader may be allowed to read again.
        shared.cv.notify_all();
        match unit {
            Unit::Decode(DecodeTask::Quick { job, head }) => run_quick(&shared, job, head),
            Unit::Decode(DecodeTask::Whole { job, bytes }) => run_whole(&shared, job, bytes),
            Unit::Intake(job) => run_intake(&shared, job),
            Unit::Folder(job) => run_folder(&shared, job),
        }
    }
}

fn video_loop(shared: Arc<Shared>) {
    loop {
        let job = {
            let mut inner = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(job) = inner.q.videos.pop_front() {
                    inner.running += 1;
                    inner.in_flight.insert((job.path.clone(), job.want));
                    break job;
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        run_video(&shared, job);
    }
}

fn fill_loop(shared: Arc<Shared>) {
    loop {
        let req = {
            let mut inner = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(req) = inner.fill.clone() {
                    break req;
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        let max_folders = if req.deep { 1_000 } else { 1 };
        let epoch = req.epoch;
        let start = {
            let mut inner = shared.lock();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if inner.epoch != epoch {
                    break false;
                }
                if inner.fill_can_run() {
                    break true;
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        if !start {
            continue;
        }
        let cb = |_: &Path, _: Outcome| -> bool {
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return false;
                }
                let mut inner = shared.lock();
                if inner.epoch != epoch {
                    return false;
                }
                if inner.fill_can_run() {
                    return true;
                }
                inner = shared.cv.wait(inner).unwrap_or_else(|e| e.into_inner());
            }
        };
        cache_tree_run(
            &shared.ops,
            &req.dir,
            max_folders,
            Some(&shared.failed),
            &cb,
        );
        let mut inner = shared.lock();
        if inner.fill.as_ref().is_some_and(|r| r.epoch == epoch) {
            inner.fill = None;
        }
    }
}

struct Engine {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl Engine {
    fn new(ops: Ops, sink: Sink) -> Self {
        let decoders = photo_decoders();
        let shared = Arc::new(Shared {
            ops,
            sink,
            inner: Mutex::new(Inner::default()),
            cv: Condvar::new(),
            stop: AtomicBool::new(false),
            failed: Arc::new(Failures::default()),
            decoders,
        });
        let mut workers = Vec::new();
        {
            let shared = shared.clone();
            workers.push(std::thread::spawn(move || reader_loop(shared)));
        }
        for _ in 0..decoders {
            let shared = shared.clone();
            workers.push(std::thread::spawn(move || decoder_loop(shared)));
        }
        for _ in 0..3 {
            let shared = shared.clone();
            workers.push(std::thread::spawn(move || video_loop(shared)));
        }
        {
            let shared = shared.clone();
            workers.push(std::thread::spawn(move || fill_loop(shared)));
        }
        Engine { shared, workers }
    }

    fn replace(&self, jobs: Vec<Job>) {
        let mut inner = self.shared.lock();
        inner.replace(jobs);
        drop(inner);
        self.shared.cv.notify_all();
    }

    fn fill(&self, dir: PathBuf, deep: bool) {
        let mut inner = self.shared.lock();
        inner.epoch += 1;
        let epoch = inner.epoch;
        inner.fill = Some(FillReq { dir, deep, epoch });
        drop(inner);
        self.shared.cv.notify_all();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.cv.notify_all();
        // Detach: a worker may still be inside a decode or an external tool.
        self.workers.clear();
    }
}

/// Paths the viewer must keep: the open photo and its neighbours.
fn viewer_paths(state: &State) -> Vec<Arc<Path>> {
    if state.screen != Screen::Viewer {
        return Vec::new();
    }
    let first = state.selected.saturating_sub(1);
    let last = (state.selected + 1).min(state.entries.len().saturating_sub(1));
    state
        .entries
        .get(first..=last)
        .map(|entries| entries.iter().map(|e| e.path.clone()).collect())
        .unwrap_or_default()
}

/// Stores one delivery in `State::slots` and keeps the off-screen grid within budget.
pub(crate) fn deliver(state: &mut State, delivery: Delivery) {
    match delivery {
        Delivery::Ready(path, want, (w, h, rgba)) => {
            let pixels = match want {
                // The grid drops its RAM copy after upload; the viewer keeps one.
                Want::Thumb(_) => Pixels::from_rgba_gpu_only(w, h, rgba),
                Want::Px(_) => Pixels::from_rgba(w, h, rgba),
            };
            let key = (path.clone(), want);
            state.slots.insert(key.clone(), Slot::Ready(pixels));
            state.note_slot(&key);
        }
        Delivery::Failed(path, want, why) => {
            let key = (path.clone(), want);
            // A late failure for a stale job must not hide a good image already shown.
            if matches!(state.slots.get(&key), Some(Slot::Ready(_))) {
                return;
            }
            state.slots.insert(key.clone(), Slot::Failed(why));
            state.note_slot(&key);
        }
    }
    let sized: Vec<(SlotKey, u64)> = state
        .slots
        .iter()
        .map(|(key, slot)| (key.clone(), slot_bytes(slot)))
        .collect();
    let protect = viewer_paths(state);
    for key in eviction_targets(
        &state.entries,
        state.visible.clone(),
        &protect,
        BUDGET_BYTES,
        &sized,
    ) {
        state.slots.remove(&key);
    }
}

/// Reads, decodes and caches files for the running app.
pub struct Loader {
    engine: Arc<Engine>,
}

impl Loader {
    pub fn start(handle: AppHandle<State>) -> Self {
        let sink: Sink = Arc::new(move |delivery| {
            let handle = handle.clone();
            handle.update(move |state, _tx| deliver(state, delivery));
        });
        Loader {
            engine: Arc::new(Engine::new(Ops::real(), sink)),
        }
    }

    /// Replaces the queue. The first job is the most urgent.
    pub fn replace(&self, jobs: Vec<Job>) {
        self.engine.replace(jobs);
    }

    /// Caches `dir`, and its subfolders if `deep`, in the background. A new call replaces the old one.
    pub fn fill(&self, dir: PathBuf, deep: bool) {
        self.engine.fill(dir, deep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    fn entry(name: &str) -> Entry {
        Entry {
            path: Arc::from(PathBuf::from(name)),
            name: Arc::from(name),
            kind: Kind::Image,
            mtime: 1,
            taken: 1,
            size: 1,
            created: None,
        }
    }

    fn job(name: &str, kind: Kind, want: Want) -> Job {
        Job {
            path: Arc::from(PathBuf::from(name)),
            mtime: 1,
            kind,
            want,
        }
    }

    fn rgba(w: u32, h: u32) -> Rgba {
        (w, h, vec![200; (w * h * 4) as usize])
    }

    fn blank_ops() -> Ops {
        Ops {
            cache: PathBuf::from("fondly-loader-unused"),
            read_head: Arc::new(|_| Ok(Vec::new())),
            read_all: Arc::new(|_| Ok(Vec::new())),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(|_, _, _| Err("no decoder".to_string())),
            video: Arc::new(|_, _| Err("no video".to_string())),
            cache_read: Arc::new(|_, _, _| None),
            cache_write: Arc::new(|_, _, _, _| Ok(())),
        }
    }

    /// A unique temporary folder, removed when dropped. Never touches the real cache.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            static COUNT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "fondly-loader-{}-{tag}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fondly-loader-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    fn decoder_count() -> usize {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .saturating_sub(2)
            .clamp(1, 6)
    }

    fn channel_sink() -> (Sink, Receiver<Delivery>) {
        let (tx, rx): (Sender<Delivery>, Receiver<Delivery>) = mpsc::channel();
        let sink: Sink = Arc::new(move |delivery| {
            let _ = tx.send(delivery);
        });
        (sink, rx)
    }

    fn next_delivery(rx: &Receiver<Delivery>) -> Delivery {
        rx.recv_timeout(WAIT).expect("delivery timed out")
    }

    #[test]
    fn queue_order_kept() {
        let mut q = Queues::default();
        let a = job("/t/a.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let b = job("/t/b.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let v = job("/t/c.mp4", Kind::Video, Want::Thumb(Tier::Large));
        q.replace(vec![a.clone(), v.clone(), b.clone()]);
        assert_eq!(q.photos.iter().cloned().collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(q.videos.iter().cloned().collect::<Vec<_>>(), vec![v]);
        assert_eq!(q.pending(), 3);
    }

    #[test]
    fn dropped_jobs_never_run() {
        let mut q = Queues::default();
        let a = job("/t/a.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let b = job("/t/b.jpg", Kind::Image, Want::Thumb(Tier::Large));
        q.replace(vec![a.clone(), b.clone()]);
        // A decoder pops `a`; `b` is never started.
        assert_eq!(q.photos.pop_front(), Some(a.clone()));
        q.replace(vec![a.clone()]);
        assert_eq!(q.pending(), 1);
        assert_eq!(q.photos.front(), Some(&a));
        assert!(
            !q.photos
                .iter()
                .chain(q.videos.iter())
                .any(|job| job.path == b.path),
            "dropped job stayed queued"
        );
    }

    #[test]
    fn the_queue_drops_other_files() {
        let mut q = Queues::default();
        let photo = job("/t/a.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let other = job("/t/b.zip", Kind::Other, Want::Thumb(Tier::Large));
        q.replace(vec![photo, other]);
        assert_eq!(q.pending(), 1, "only the photo is queued");
        assert!(
            !q.photos
                .iter()
                .chain(q.videos.iter())
                .chain(q.folders.iter())
                .any(|job| job.kind == Kind::Other),
            "an Other file has no preview work"
        );
    }

    #[test]
    fn on_screen_slots_survive() {
        let entries: Vec<Entry> = (0..12).map(|i| entry(&format!("/t/{i}.jpg"))).collect();
        let sized: Vec<(SlotKey, u64)> = entries
            .iter()
            .map(|e| ((e.path.clone(), Want::Thumb(Tier::Large)), 1000))
            .collect();
        // The viewer's current photo, three entries above the visible range.
        let protect = vec![entries[3].path.clone()];
        let targets = eviction_targets(&entries, 4..8, &protect, 2_000, &sized);
        let index = |p: &Arc<Path>| entries.iter().position(|e| &e.path == p).unwrap();
        for (key, _) in &targets {
            let i = index(key);
            assert!(!(4..8).contains(&i), "on-screen slot {i} was dropped");
            assert_ne!(i, 3, "the viewer's photo was dropped");
        }
        // 7 off-screen slots of 1000 bytes, budget 2000: five must go.
        assert_eq!(targets.len(), 5);
        let distance = |i: usize| if i < 4 { 4 - i } else { i - 7 };
        let mut last = usize::MAX;
        for (key, _) in &targets {
            let d = distance(index(key));
            assert!(d <= last, "eviction was not farthest-first");
            last = d;
        }
    }

    #[test]
    fn fill_yields_to_visible_tiles() {
        let mut inner = Inner::default();
        assert!(inner.fill_can_run(), "empty queue lets fill run");
        inner
            .q
            .replace(vec![job("/t/a.jpg", Kind::Image, Want::Thumb(Tier::Large))]);
        assert!(!inner.fill_can_run(), "visible tiles go first");
        inner.q.replace(Vec::new());
        assert!(inner.fill_can_run());
        inner.wholes.push_back(ReadTask::Whole(job(
            "/t/a.jpg",
            Kind::Image,
            Want::Thumb(Tier::Large),
        )));
        assert!(!inner.fill_can_run(), "a read in flight holds fill back");
        inner.wholes.clear();
        inner.running = 1;
        assert!(!inner.fill_can_run(), "a running job holds fill back");
        inner.running = 0;
        assert!(inner.fill_can_run());
    }

    #[test]
    fn photos_finish_while_all_videos_block() {
        let started = Arc::new(AtomicUsize::new(0));
        let (start_tx, start_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let started_video = started.clone();
        let gate_video = gate.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![0; 16])),
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            decode: Arc::new(|_, _, _| Ok(rgba(16, 16))),
            video: Arc::new(move |_, _| {
                started_video.fetch_add(1, Ordering::SeqCst);
                let _ = start_tx.send(());
                let (lock, cv) = &*gate_video;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = cv.wait(go).unwrap();
                }
                Err("blocked".to_string())
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let photo = job("/t/photo.jpg", Kind::Image, Want::Px(16));
        let videos: Vec<Job> = (0..3)
            .map(|i| {
                job(
                    &format!("/t/v{i}.mp4"),
                    Kind::Video,
                    Want::Thumb(Tier::Large),
                )
            })
            .collect();
        let mut jobs = videos;
        jobs.push(photo.clone());
        engine.replace(jobs);
        for _ in 0..3 {
            start_rx
                .recv_timeout(WAIT)
                .expect("video worker never started");
        }
        assert_eq!(started.load(Ordering::SeqCst), 3);
        match next_delivery(&rx) {
            Delivery::Ready(path, want, _) => {
                assert_eq!(&*path, &*photo.path, "wrong photo delivered");
                assert_eq!(want, Want::Px(16));
            }
            Delivery::Failed(_, _, why) => panic!("photo failed: {why}"),
        }
    }

    #[test]
    fn failed_file_is_not_retried() {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_decode = calls.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 8])),
            read_all: Arc::new(|_| Ok(vec![1; 8])),
            decode: Arc::new(move |_, _, _| {
                calls_decode.fetch_add(1, Ordering::SeqCst);
                Err("damaged".to_string())
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let broken = job("/t/broken.jpg", Kind::Image, Want::Thumb(Tier::Large));
        engine.replace(vec![broken.clone()]);
        assert!(matches!(next_delivery(&rx), Delivery::Failed(..)));
        engine.replace(vec![broken.clone()]);
        assert!(matches!(next_delivery(&rx), Delivery::Failed(..)));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "decode ran twice");
    }

    #[test]
    fn cache_tree_skips_symlinks_and_dotfolders_and_stops() {
        let dir = scratch("tree");
        let a = dir.join("a.jpg");
        fs::write(&a, b"").unwrap();
        let hidden = dir.join(".hidden");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join("b.jpg"), b"").unwrap();
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("c.jpg"), b"").unwrap();
        std::os::unix::fs::symlink(&a, dir.join("link.jpg")).unwrap();
        std::os::unix::fs::symlink(&sub, dir.join("dirlink")).unwrap();

        let seen = Mutex::new(Vec::new());
        cache_tree(&dir, &dir, 1_000, &|path, _outcome| {
            seen.lock().unwrap().push(path.to_path_buf());
            true
        });
        let seen = seen.into_inner().unwrap();
        let names: Vec<String> = seen
            .iter()
            .map(|p| p.strip_prefix(&dir).unwrap().display().to_string())
            .collect();
        assert!(names.iter().any(|n| n == "a.jpg"), "root photo skipped");
        assert!(
            names.iter().any(|n| n == "sub/c.jpg"),
            "subfolder photo skipped"
        );
        assert!(
            !names
                .iter()
                .any(|n| n.contains(".hidden") || n.contains("link")),
            "dotfolder or symlink was walked: {names:?}"
        );

        let count = Mutex::new(0);
        cache_tree(&dir, &dir, 1_000, &|_, _| {
            *count.lock().unwrap() += 1;
            false
        });
        assert_eq!(*count.lock().unwrap(), 1, "cache_tree ignored stop");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replace_drops_unstarted_reads() {
        let target = job("/t/target.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let children: Vec<Job> = (0..30)
            .map(|i| {
                job(
                    &format!("/t/old{i}.jpg"),
                    Kind::Image,
                    Want::Thumb(Tier::Large),
                )
            })
            .collect();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let reads = heads.clone();
        let target_path = target.path.clone();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_read = gate.clone();
        let ops = Ops {
            read_head: Arc::new(move |path| {
                reads.lock().unwrap().push(path.to_path_buf());
                if path == &*target_path {
                    let _ = started_tx.send(());
                    let (lock, cv) = &*gate_read;
                    let mut go = lock.lock().unwrap();
                    while !*go {
                        go = cv.wait(go).unwrap();
                    }
                }
                Ok(vec![0; 16])
            }),
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(|_, _, _| Ok(rgba(16, 16))),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        // Start the target read first so it is provably the read in flight.
        engine.replace(vec![target.clone()]);
        started_rx.recv_timeout(WAIT).expect("reader never started");
        let mut jobs = vec![target.clone()];
        jobs.extend(children.iter().cloned());
        engine.replace(jobs);
        engine.replace(vec![target.clone()]);
        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        assert!(matches!(
            next_delivery(&rx),
            Delivery::Ready(path, Want::Thumb(Tier::Large), _) if *path == *target.path
        ));
        // Give stale work time to run on the broken scheduler.
        std::thread::sleep(Duration::from_millis(300));
        let heads = heads.lock().unwrap();
        let stale: Vec<&PathBuf> = heads
            .iter()
            .filter(|p| p.as_path() != &*target.path)
            .collect();
        assert!(stale.is_empty(), "dropped reads still ran: {stale:?}");
    }

    #[test]
    fn in_flight_job_is_not_requeued() {
        let calls = Arc::new(AtomicUsize::new(0));
        let decode_calls = calls.clone();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_decode = gate.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 16])),
            read_all: Arc::new(|_| Ok(vec![1; 16])),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(move |_, _, _| {
                decode_calls.fetch_add(1, Ordering::SeqCst);
                let _ = started_tx.send(());
                let (lock, cv) = &*gate_decode;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = cv.wait(go).unwrap();
                }
                Ok(rgba(16, 16))
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let one = job("/t/one.jpg", Kind::Image, Want::Thumb(Tier::Large));
        engine.replace(vec![one.clone()]);
        started_rx.recv_timeout(WAIT).expect("decode never started");
        for _ in 0..5 {
            engine.replace(vec![one.clone()]);
        }
        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        assert!(matches!(next_delivery(&rx), Delivery::Ready(..)));
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "a duplicate delivery arrived"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "job decoded more than once"
        );
    }

    #[test]
    fn px_slots_are_evicted_too() {
        let entries: Vec<Entry> = (0..12).map(|i| entry(&format!("/t/{i}.jpg"))).collect();
        let mut sized: Vec<(SlotKey, u64)> = entries
            .iter()
            .map(|e| ((e.path.clone(), Want::Thumb(Tier::Large)), 1000))
            .collect();
        // Off-screen viewer originals are the memory that used to grow without limit.
        for i in [0usize, 1, 9] {
            sized.push(((entries[i].path.clone(), Want::Px(8192)), 2_000));
        }
        // On-screen and protected originals must survive.
        sized.push(((entries[5].path.clone(), Want::Px(8192)), 2_000));
        sized.push(((entries[10].path.clone(), Want::Px(8192)), 2_000));
        let protect = vec![entries[10].path.clone()];
        let targets = eviction_targets(&entries, 4..8, &protect, 1_000, &sized);
        assert!(!targets.is_empty(), "Px slots were never counted");
        let index = |p: &Arc<Path>| entries.iter().position(|e| &e.path == p).unwrap();
        for key in &targets {
            let i = index(&key.0);
            assert!(!(4..8).contains(&i), "on-screen slot {i} was dropped");
            assert_ne!(i, 10, "the viewer's current photo was dropped");
        }
        // The three off-screen Px slots must be counted as candidates.
        let px_targets = targets
            .iter()
            .filter(|(_, want)| matches!(want, Want::Px(_)))
            .count();
        assert!(px_targets >= 1, "no Px slot was evicted: {targets:?}");
    }

    #[test]
    fn reader_pauses_while_decodes_are_backed_up() {
        let n = 60usize;
        let decoders = decoder_count();
        let reads = Arc::new(AtomicUsize::new(0));
        let reads_count = reads.clone();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_decode = gate.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![0; 16])),
            read_all: Arc::new(move |_| {
                reads_count.fetch_add(1, Ordering::SeqCst);
                Ok(vec![0; 16])
            }),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(move |_, _, _| {
                let _ = started_tx.send(());
                let (lock, cv) = &*gate_decode;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = cv.wait(go).unwrap();
                }
                Ok(rgba(16, 16))
            }),
            ..blank_ops()
        };
        let (sink, _rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let jobs: Vec<Job> = (0..n)
            .map(|i| job(&format!("/t/p{i}.jpg"), Kind::Image, Want::Px(16)))
            .collect();
        engine.replace(jobs);
        // Every decoder must be stuck inside a decode before we measure the reader.
        for _ in 0..decoders {
            started_rx
                .recv_timeout(WAIT)
                .expect("a decoder never started decoding");
        }
        std::thread::sleep(Duration::from_millis(300));
        let count = reads.load(Ordering::SeqCst);
        assert!(
            count <= 3 * decoders + 2,
            "reader read {count} files while {decoders} decoders were blocked"
        );
        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
    }

    #[test]
    fn fill_remembers_failures() {
        let dir = Scratch::new("fill-fail");
        fs::write(dir.path().join("broken.jpg"), b"broken").unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let decode_calls = calls.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 8])),
            read_all: Arc::new(|_| Ok(vec![1; 8])),
            decode: Arc::new(move |_, _, _| {
                decode_calls.fetch_add(1, Ordering::SeqCst);
                Err("damaged".to_string())
            }),
            ..blank_ops()
        };
        let (sink, _rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let wait_fill_idle = |engine: &Engine| {
            let deadline = std::time::Instant::now() + WAIT;
            loop {
                if engine.shared.lock().fill.is_none() {
                    return;
                }
                assert!(std::time::Instant::now() < deadline, "fill did not finish");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        engine.fill(dir.path().to_path_buf(), false);
        wait_fill_idle(&engine);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "first fill did not run");
        engine.fill(dir.path().to_path_buf(), false);
        wait_fill_idle(&engine);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "fill retried a remembered failure"
        );
    }

    #[test]
    fn cache_tree_writes_under_the_cache_root() {
        let tmp = Scratch::new("cache-root");
        let photos = tmp.path().join("photos");
        let sub = photos.join("sub");
        let cache = tmp.path().join("cache");
        fs::create_dir_all(&sub).unwrap();
        let one = photos.join("one.jpg");
        let two = sub.join("two.png");
        fs::copy(fixtures().join("gradient.jpg"), &one).unwrap();
        fs::copy(fixtures().join("gradient.png"), &two).unwrap();
        let seen = Mutex::new(Vec::new());
        cache_tree(&cache, &photos, 1_000, &|path, outcome| {
            seen.lock().unwrap().push((path.to_path_buf(), outcome));
            true
        });
        for photo in [&one, &two] {
            assert!(
                thumbs::cache_file(&cache, photo, Tier::XLarge).exists(),
                "x-large missing under the cache root for {}",
                photo.display()
            );
            assert!(
                thumbs::cache_file(&cache, photo, Tier::Large).exists(),
                "large missing under the cache root for {}",
                photo.display()
            );
        }
        let seen = seen.into_inner().unwrap();
        assert!(
            seen.iter().all(|(_, o)| *o == Outcome::Made),
            "first run did not make previews: {seen:?}"
        );
        let second = Mutex::new(Vec::new());
        cache_tree(&cache, &photos, 1_000, &|path, outcome| {
            second.lock().unwrap().push((path.to_path_buf(), outcome));
            true
        });
        let second = second.into_inner().unwrap();
        assert!(
            second.iter().all(|(_, o)| *o == Outcome::Cached),
            "second run did not report Cached: {second:?}"
        );
    }

    #[test]
    fn cache_tree_photos_do_not_wait_for_videos() {
        let dir = Scratch::new("cache-split");
        fs::write(dir.path().join("a.mp4"), b"video").unwrap();
        fs::write(dir.path().join("b.jpg"), b"photo").unwrap();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_video = gate.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 8])),
            read_all: Arc::new(|_| Ok(vec![1; 8])),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(|_, _, _| Ok(rgba(4, 4))),
            video: Arc::new(move |_, _| {
                let (lock, cv) = &*gate_video;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = cv.wait(go).unwrap();
                }
                Ok(rgba(4, 4))
            }),
            ..blank_ops()
        };
        let (tx, rx) = mpsc::channel::<(PathBuf, Outcome)>();
        let tx = Arc::new(Mutex::new(tx));
        let dir_path = dir.path().to_path_buf();
        let handle = std::thread::spawn(move || {
            let cb = |path: &Path, outcome: Outcome| {
                let _ = tx.lock().unwrap().send((path.to_path_buf(), outcome));
                true
            };
            cache_tree_run(&ops, &dir_path, 1_000, None, &cb);
        });
        let got = rx.recv_timeout(WAIT);
        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
        handle.join().unwrap();
        let got = got.expect("a blocked video held up a photo");
        assert!(
            got.0.ends_with("b.jpg"),
            "unexpected first result: {:?}",
            got.0
        );
    }

    fn stop_returns(ext: &str) {
        let dir = scratch(&format!("stop-{ext}"));
        for i in 0..60 {
            fs::write(dir.join(format!("{i:02}.{ext}")), b"x").unwrap();
        }
        let ops = Ops {
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            decode: Arc::new(|_, _, _| {
                std::thread::sleep(Duration::from_millis(30));
                Ok(rgba(16, 16))
            }),
            video: Arc::new(|_, _| {
                std::thread::sleep(Duration::from_millis(30));
                Ok(rgba(16, 16))
            }),
            ..blank_ops()
        };
        let (tx, rx) = mpsc::channel();
        let walked = dir.clone();
        std::thread::spawn(move || {
            cache_tree_run(&ops, &walked, 1, None, &|_, _| false);
            let _ = tx.send(());
        });
        let stopped = rx.recv_timeout(WAIT).is_ok();
        let _ = fs::remove_dir_all(&dir);
        assert!(stopped, "cache_tree hung after on_file returned false");
    }

    #[test]
    fn stopping_with_a_full_video_queue_returns() {
        stop_returns("mp4");
    }

    #[test]
    fn stopping_with_a_full_photo_queue_returns() {
        stop_returns("jpg");
    }

    #[test]
    fn second_fill_runs_while_the_first_is_in_flight() {
        let first = Scratch::new("fill-first");
        let second = Scratch::new("fill-second");
        for i in 0..60 {
            fs::write(first.path().join(format!("{i:02}.jpg")), b"x").unwrap();
        }
        let target = second.path().join("target.jpg");
        fs::write(&target, b"x").unwrap();

        let written = Arc::new(Mutex::new(Vec::new()));
        let record = written.clone();
        let ops = Ops {
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            decode: Arc::new(|_, _, _| {
                std::thread::sleep(Duration::from_millis(10));
                Ok(rgba(16, 16))
            }),
            cache_write: Arc::new(move |path, _, _, _| {
                record.lock().unwrap().push(path.to_path_buf());
                Ok(())
            }),
            ..blank_ops()
        };
        let (sink, _rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        engine.fill(first.path().to_path_buf(), false);
        let started = std::time::Instant::now() + WAIT;
        while !written
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.starts_with(first.path()))
        {
            assert!(
                std::time::Instant::now() < started,
                "the first fill never started"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        engine.fill(second.path().to_path_buf(), false);
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            if written.lock().unwrap().iter().any(|p| p == &target) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the second fill never cached its file"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn blocked_cache_write_does_not_hold_back_delivery() {
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let gate_write = gate.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![0; 16])),
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            decode: Arc::new(|_, _, _| Ok(rgba(16, 16))),
            cache_write: Arc::new(move |_, _, _, _| {
                let _ = started_tx.send(());
                let (lock, cv) = &*gate_write;
                let mut go = lock.lock().unwrap();
                while !*go {
                    go = cv.wait(go).unwrap();
                }
                Ok(())
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        engine.replace(vec![job(
            "/t/slow-write.jpg",
            Kind::Image,
            Want::Thumb(Tier::Large),
        )]);
        started_rx.recv_timeout(WAIT).expect("write never started");
        assert!(
            matches!(next_delivery(&rx), Delivery::Ready(..)),
            "the blocked write held back the delivery"
        );
        {
            let (lock, cv) = &*gate;
            *lock.lock().unwrap() = true;
            cv.notify_all();
        }
    }

    #[test]
    fn previews_read_every_head_before_any_whole_file() {
        let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let head_events = events.clone();
        let whole_events = events.clone();
        let ops = Ops {
            read_head: Arc::new(move |_| {
                head_events.lock().unwrap().push("head");
                std::thread::sleep(Duration::from_millis(2));
                Ok(vec![0; 16])
            }),
            read_all: Arc::new(move |_| {
                whole_events.lock().unwrap().push("whole");
                Ok(vec![0; 16])
            }),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(|_, _, _| Ok(rgba(16, 16))),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let jobs: Vec<Job> = (0..8)
            .map(|i| {
                job(
                    &format!("/t/p{i}.jpg"),
                    Kind::Image,
                    Want::Thumb(Tier::Large),
                )
            })
            .collect();
        engine.replace(jobs);
        for _ in 0..8 {
            assert!(
                matches!(next_delivery(&rx), Delivery::Ready(..)),
                "thumbnail never arrived"
            );
        }
        let events = events.lock().unwrap().clone();
        let first_whole = events
            .iter()
            .position(|e| *e == "whole")
            .expect("no read_all");
        let last_head = events
            .iter()
            .rposition(|e| *e == "head")
            .expect("no read_head");
        assert!(
            first_whole > last_head,
            "a whole file was read before every preview: {events:?}"
        );
    }

    #[test]
    fn viewer_original_at_the_queue_front_reads_before_grid_heads() {
        let mut inner = Inner::default();
        let view = job("/t/view.jpg", Kind::Image, Want::Px(800));
        let thumb = job("/t/grid.jpg", Kind::Image, Want::Thumb(Tier::Large));
        inner.q.replace(vec![view.clone(), thumb.clone()]);
        inner.q.photos.clear();
        inner.orders.insert((view.path.clone(), view.want), 0);
        inner.orders.insert((thumb.path.clone(), thumb.want), 1);
        inner.heads.push_back(ReadTask::Head(thumb));
        inner.wholes.push_back(ReadTask::Whole(view.clone()));
        assert!(
            matches!(inner.pop_read(), Some(ReadTask::Whole(j)) if j == view),
            "the viewer's original waited behind grid heads"
        );
    }

    #[test]
    fn xxlarge_thumb_writes_every_size_and_decodes_once() {
        let decodes = Arc::new(AtomicUsize::new(0));
        let count = decodes.clone();
        let stored: Arc<Mutex<HashMap<Tier, Rgba>>> = Arc::new(Mutex::new(HashMap::new()));
        let write = stored.clone();
        let read = stored.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![0; 16])),
            read_all: Arc::new(|_| Ok(vec![0; 16])),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(move |_, _, _| {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(rgba(64, 64))
            }),
            cache_read: Arc::new(move |_, _, tier| read.lock().unwrap().get(&tier).cloned()),
            cache_write: Arc::new(move |_, _, tier, image| {
                write.lock().unwrap().insert(tier, image.clone());
                Ok(())
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let photo = job("/t/xx.jpg", Kind::Image, Want::Thumb(Tier::XxLarge));
        engine.replace(vec![photo.clone()]);
        assert!(
            matches!(
                next_delivery(&rx),
                Delivery::Ready(_, Want::Thumb(Tier::XxLarge), _)
            ),
            "the first XxLarge preview never arrived"
        );
        let deadline = std::time::Instant::now() + WAIT;
        loop {
            let got = stored.lock().unwrap();
            let all = [Tier::XLarge, Tier::Large, Tier::XxLarge]
                .iter()
                .all(|tier| got.contains_key(tier));
            drop(got);
            if all {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "not every cache size was written"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let tiers: Vec<Tier> = stored.lock().unwrap().keys().copied().collect();
        for tier in [Tier::XLarge, Tier::Large, Tier::XxLarge] {
            assert!(tiers.contains(&tier), "{tier:?} missing from {tiers:?}");
        }
        engine.replace(vec![photo]);
        assert!(
            matches!(
                next_delivery(&rx),
                Delivery::Ready(_, Want::Thumb(Tier::XxLarge), _)
            ),
            "the cached XxLarge preview never arrived"
        );
        assert_eq!(
            decodes.load(Ordering::SeqCst),
            1,
            "the second job decoded again"
        );
    }

    #[test]
    fn failed_delivery_does_not_replace_a_ready_slot() {
        let mut state = State::new(PathBuf::from("/t/failed-ready"));
        let path: Arc<Path> = Arc::from(Path::new("/t/a.jpg"));
        let want = Want::Px(16);
        deliver(&mut state, Delivery::Ready(path.clone(), want, rgba(8, 8)));
        let key = (path.clone(), want);
        assert!(
            matches!(state.slots.get(&key), Some(Slot::Ready(_))),
            "setup failed"
        );
        deliver(
            &mut state,
            Delivery::Failed(path, want, Arc::from("broken")),
        );
        assert!(
            matches!(state.slots.get(&key), Some(Slot::Ready(_))),
            "a late failure hid a ready image"
        );
    }

    fn set_mtime(path: &Path, secs: u64) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(secs)))
            .unwrap();
    }

    #[test]
    fn plan_file_only_says_cached_when_both_sizes_are_current() {
        let dir = Scratch::new("plan-mtime");
        let photo = dir.path().join("a.jpg");
        fs::write(&photo, b"photo").unwrap();
        set_mtime(&photo, 1_000);
        let root = Scratch::new("plan-cache");
        let ops = Ops {
            cache: root.path().to_path_buf(),
            cache_read: Arc::new(|_, _, _| None),
            ..blank_ops()
        };
        for tier in [Tier::Large, Tier::XLarge] {
            let file = thumbs::cache_file(&ops.cache, &photo, tier);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, b"png").unwrap();
            set_mtime(&file, 2_000);
        }
        assert!(
            matches!(
                plan_file(&ops, &photo, None),
                Planned::Done(Outcome::Cached)
            ),
            "current x-large and large files were not reported as cached"
        );
        set_mtime(&thumbs::cache_file(&ops.cache, &photo, Tier::Large), 500);
        assert!(
            matches!(plan_file(&ops, &photo, None), Planned::Work { .. }),
            "a stale large file was accepted as cached"
        );
    }

    #[test]
    fn cache_tree_reports_a_write_failure_as_no_preview() {
        let dir = Scratch::new("write-fail");
        fs::write(dir.path().join("a.jpg"), b"photo").unwrap();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 8])),
            read_all: Arc::new(|_| Ok(vec![1; 8])),
            quick: Arc::new(|_, _| None),
            decode: Arc::new(|_, _, _| Ok(rgba(16, 16))),
            cache_write: Arc::new(|_, _, _, _| Err(io::Error::other("disk full"))),
            ..blank_ops()
        };
        let seen = Mutex::new(Vec::new());
        cache_tree_run(&ops, dir.path(), 1, None, &|path, outcome| {
            seen.lock().unwrap().push((path.to_path_buf(), outcome));
            true
        });
        let seen = seen.into_inner().unwrap();
        let (_, outcome) = &seen[0];
        match outcome {
            Outcome::NoPreview(why) => {
                assert!(why.contains("cache"), "unclear reason: {why}");
                assert!(why.contains("disk full"), "unclear reason: {why}");
            }
            other => panic!("expected NoPreview, got {other:?}"),
        }
    }

    #[test]
    fn folder_job_waits_in_its_own_queue() {
        let mut q = Queues::default();
        let photo = job("/t/a.jpg", Kind::Image, Want::Thumb(Tier::Large));
        let folder = job("/t/album", Kind::Folder, Want::Thumb(Tier::XLarge));
        q.replace(vec![photo.clone(), folder.clone()]);
        assert_eq!(
            q.folders.iter().cloned().collect::<Vec<_>>(),
            vec![folder],
            "the folder job did not land in its own queue"
        );
        assert_eq!(
            q.photos.iter().cloned().collect::<Vec<_>>(),
            vec![photo],
            "the photo job left its queue"
        );
        assert_eq!(q.pending(), 2, "pending did not count the folder job");
    }

    fn folder_job(path: &Path, want: Want) -> Job {
        Job {
            path: Arc::from(path),
            mtime: 1,
            kind: Kind::Folder,
            want,
        }
    }

    /// Cached solids for every photo under `dir`, by name, so a mosaic needs no disk.
    fn cached_solids(dir: &Path) -> CacheRead {
        let dir = dir.to_path_buf();
        Arc::new(move |path, _, _| path.starts_with(&dir).then(|| rgba(64, 64)))
    }

    #[test]
    fn folder_job_delivers_a_mosaic_from_cached_thumbnails() {
        let dir = Scratch::new("folder-cached");
        for name in ["01.jpg", "02.jpg", "03.jpg"] {
            fs::write(dir.path().join(name), b"photo").unwrap();
        }
        let (sink, rx) = channel_sink();
        let ops = Ops {
            cache_read: cached_solids(dir.path()),
            ..blank_ops()
        };
        let engine = Engine::new(ops, sink);
        let folder = folder_job(dir.path(), Want::Thumb(Tier::XLarge));
        engine.replace(vec![folder.clone()]);
        match next_delivery(&rx) {
            Delivery::Ready(path, want, (w, h, _)) => {
                assert_eq!(&*path, &*folder.path, "wrong folder delivered");
                assert_eq!(want, Want::Thumb(Tier::XLarge));
                assert_eq!((w, h), (512, 512), "the mosaic was not 512 by 512");
            }
            Delivery::Failed(_, _, why) => panic!("folder failed: {why}"),
        }
    }

    #[test]
    fn folder_job_borrows_its_first_subfolder() {
        let dir = Scratch::new("folder-borrow");
        let album = dir.path().join("album");
        fs::create_dir_all(&album).unwrap();
        for name in ["01.jpg", "02.jpg"] {
            fs::write(album.join(name), b"photo").unwrap();
        }
        let (sink, rx) = channel_sink();
        let ops = Ops {
            cache_read: cached_solids(dir.path()),
            ..blank_ops()
        };
        let engine = Engine::new(ops, sink);
        let folder = folder_job(dir.path(), Want::Thumb(Tier::XLarge));
        engine.replace(vec![folder.clone()]);
        match next_delivery(&rx) {
            Delivery::Ready(path, _, (w, h, _)) => {
                assert_eq!(&*path, &*folder.path);
                assert_eq!((w, h), (512, 512), "the borrowed mosaic was not 512 by 512");
            }
            Delivery::Failed(_, _, why) => panic!("folder failed: {why}"),
        }
    }

    #[test]
    fn folder_job_fails_with_no_photos() {
        let dir = Scratch::new("folder-none");
        let (sink, rx) = channel_sink();
        let engine = Engine::new(blank_ops(), sink);
        let folder = folder_job(dir.path(), Want::Thumb(Tier::XLarge));
        engine.replace(vec![folder.clone()]);
        match next_delivery(&rx) {
            Delivery::Failed(path, want, why) => {
                assert_eq!(&*path, &*folder.path);
                assert_eq!(want, Want::Thumb(Tier::XLarge));
                assert_eq!(&*why, "No photos");
            }
            Delivery::Ready(..) => panic!("an empty folder made a mosaic"),
        }
    }

    #[test]
    fn folder_job_fails_with_an_unreadable_folder() {
        let dir = Scratch::new("folder-unreadable");
        let missing = dir.path().join("gone");
        let (sink, rx) = channel_sink();
        let engine = Engine::new(blank_ops(), sink);
        let folder = folder_job(&missing, Want::Thumb(Tier::XLarge));
        engine.replace(vec![folder]);
        match next_delivery(&rx) {
            Delivery::Failed(_, _, why) => {
                let shown = missing.display().to_string();
                assert!(why.starts_with(&shown), "unclear reason: {why}");
            }
            Delivery::Ready(..) => panic!("a missing folder made a mosaic"),
        }
    }

    #[test]
    fn folder_job_never_reads_a_whole_file() {
        let dir = Scratch::new("folder-head");
        fs::write(dir.path().join("01.jpg"), b"photo").unwrap();
        let whole = Arc::new(AtomicBool::new(false));
        let whole_flag = whole.clone();
        let decoded = Arc::new(AtomicBool::new(false));
        let decode_flag = decoded.clone();
        let ops = Ops {
            read_head: Arc::new(|_| Ok(vec![1; 8])),
            read_all: Arc::new(move |_| {
                whole_flag.store(true, Ordering::SeqCst);
                Ok(vec![1; 8])
            }),
            quick: Arc::new(|_, _| Some(rgba(32, 32))),
            decode: Arc::new(move |_, _, _| {
                decode_flag.store(true, Ordering::SeqCst);
                Ok(rgba(16, 16))
            }),
            ..blank_ops()
        };
        let (sink, rx) = channel_sink();
        let engine = Engine::new(ops, sink);
        let folder = folder_job(dir.path(), Want::Thumb(Tier::XLarge));
        engine.replace(vec![folder]);
        assert!(matches!(next_delivery(&rx), Delivery::Ready(..)));
        assert!(
            !whole.load(Ordering::SeqCst),
            "a folder job read a whole file"
        );
        assert!(
            !decoded.load(Ordering::SeqCst),
            "a folder job decoded a whole file"
        );
    }
}
