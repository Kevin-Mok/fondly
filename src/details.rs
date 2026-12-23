//! Lengths and item counts for the list, read in the background. Card `list-core`.
use crate::listing::{Column, Layout};
use crate::state::State;
use crate::types::Kind;
use rune::AppHandle;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long `ffprobe` may take before it is ended.
const LIMIT: Duration = Duration::from_secs(5);
/// The extensions `Length` covers besides every video.
const AUDIO_EXT: [&str; 6] = ["mp3", "m4a", "flac", "wav", "ogg", "opus"];

/// One value a row shows. `None` means it could not be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Detail {
    /// Seconds.
    Length(Option<u32>),
    Items(Option<usize>),
}

/// One value to read. A file has a length and a folder has items, so a path needs only one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Ask {
    Length(Arc<Path>),
    Items(Arc<Path>),
}

struct Shared {
    queue: Mutex<Vec<Ask>>,
    wake: Condvar,
    stop: AtomicBool,
}

/// The background thread. Dropping it ends the thread.
pub struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(handle: AppHandle<State>) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Vec::new()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let thread = {
            let shared = shared.clone();
            thread::spawn(move || work(shared, handle))
        };
        Worker {
            shared,
            thread: Some(thread),
        }
    }

    /// Replaces the queue. The first ask is the most urgent.
    pub fn replace(&self, asks: Vec<Ask>) {
        *self.shared.queue.lock().unwrap_or_else(|e| e.into_inner()) = asks;
        self.shared.wake.notify_all();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn work(shared: Arc<Shared>, handle: AppHandle<State>) {
    loop {
        let ask = {
            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(ask) = queue.first().cloned() {
                    break ask;
                }
                queue = shared.wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let detail = match &ask {
            Ask::Length(path) => Detail::Length(probe_length(path)),
            Ask::Items(path) => Detail::Items(count_items(path)),
        };
        // A row that scrolled away while it was read no longer asks for anything.
        let wanted = {
            let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            match queue.iter().position(|queued| queued == &ask) {
                Some(at) => {
                    queue.remove(at);
                    true
                }
                None => false,
            }
        };
        if !wanted {
            continue;
        }
        let path = match &ask {
            Ask::Length(path) | Ask::Items(path) => path.clone(),
        };
        let handle = handle.clone();
        handle.update(move |state, _tx| {
            state.details.insert(path, detail);
        });
    }
}

/// Seconds, from `ffprobe`. Ends the process after 5 seconds.
pub fn probe_length(path: &Path) -> Option<u32> {
    let mut child = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg("-i")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => return None,
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() >= LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut text = String::new();
    child.stdout.take()?.read_to_string(&mut text).ok()?;
    let seconds: f64 = text.trim().parse().ok()?;
    if !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    Some(seconds.floor() as u32)
}

/// Entries whose name does not start with a dot.
pub fn count_items(dir: &Path) -> Option<usize> {
    let mut count = 0;
    for entry in fs::read_dir(dir).ok()? {
        let name = entry.ok()?.file_name();
        if !name.as_encoded_bytes().starts_with(b".") {
            count += 1;
        }
    }
    Some(count)
}

/// "12:34" or "1:02:03".
pub fn length_label(seconds: u32) -> String {
    let (hours, minutes, seconds) = (
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60,
    );
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// What the visible rows still need. Empty in the grid and while both columns are off.
pub fn wanted(s: &State) -> Vec<Ask> {
    if s.layout != Layout::List {
        return Vec::new();
    }
    let length = s.columns.contains(&Column::Length);
    let items = s.columns.contains(&Column::Items);
    if !length && !items {
        return Vec::new();
    }
    let len = s.entries.len();
    let start = s.visible.start.min(len);
    let end = s.visible.end.min(len).max(start);
    let mut asks = Vec::new();
    for entry in &s.entries[start..end] {
        if s.details.contains_key(&entry.path) {
            continue;
        }
        let ask = match entry.kind {
            Kind::Folder if items => Ask::Items(entry.path.clone()),
            Kind::Folder => continue,
            Kind::Video if length => Ask::Length(entry.path.clone()),
            Kind::Other if length && audio(&entry.name) => Ask::Length(entry.path.clone()),
            _ => continue,
        };
        asks.push(ask);
    }
    asks
}

/// True for the audio files Length covers; videos are covered by their kind.
fn audio(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || ext.is_empty() {
        return false;
    }
    AUDIO_EXT.contains(&ext.to_ascii_lowercase().as_str())
}

/// Gives the worker what `wanted` returns. `State::request` calls this.
pub fn request(s: &State) {
    if let Some(worker) = &s.details_worker {
        worker.replace(wanted(s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::{Column, DEFAULT_COLUMNS, Layout};
    use crate::types::{Entry, Kind};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!(
                "fondly-list-core-{}-{}-{}",
                std::process::id(),
                tag,
                n
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("create temp dir");
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(PathBuf::from(name)),
            name: Arc::from(name),
            kind,
            mtime: 1,
            taken: 1,
            size: 1,
            created: None,
        }
    }

    fn list_state(entries: Vec<Entry>, columns: Vec<Column>, layout: Layout) -> State {
        let mut s = State::new(PathBuf::from("/tmp/fondly-list-core"));
        s.entries = entries;
        s.visible = 0..s.entries.len();
        s.columns = columns;
        s.layout = layout;
        s
    }

    #[test]
    fn length_label_cases() {
        assert_eq!(length_label(0), "0:00");
        assert_eq!(length_label(9), "0:09");
        assert_eq!(length_label(60), "1:00");
        assert_eq!(length_label(754), "12:34");
        assert_eq!(length_label(3600), "1:00:00");
        assert_eq!(length_label(3723), "1:02:03");
    }

    #[test]
    fn length_of_the_fixture_video() {
        let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/one-keyframe.mp4");
        assert_eq!(probe_length(&video), Some(4), "the fixture is four seconds");
        assert_eq!(
            probe_length(&video.with_file_name("missing.mp4")),
            None,
            "a file that is not there cannot be read"
        );
    }

    #[test]
    fn items_skip_dotfiles() {
        let tmp = TempDir::new("items");
        fs::write(tmp.path().join("a.txt"), b"a").expect("write");
        fs::write(tmp.path().join("b.jpg"), b"b").expect("write");
        fs::write(tmp.path().join(".env"), b"c").expect("write");
        fs::create_dir(tmp.path().join("sub")).expect("create");
        fs::create_dir(tmp.path().join(".hidden")).expect("create");
        assert_eq!(
            count_items(tmp.path()),
            Some(3),
            "two files and one folder, no dotfiles"
        );
        assert_eq!(count_items(&tmp.path().join("missing")), None);
    }

    #[test]
    fn columns_off_do_no_work() {
        let folder = entry("album", Kind::Folder);
        let video = entry("a.mp4", Kind::Video);
        let audio = entry("b.mp3", Kind::Other);
        let photo = entry("c.jpg", Kind::Image);
        let mut s = list_state(
            vec![folder.clone(), video.clone(), audio.clone(), photo],
            DEFAULT_COLUMNS.to_vec(),
            Layout::List,
        );
        assert!(
            wanted(&s).is_empty(),
            "the default columns hold neither Length nor Items"
        );

        s.columns.push(Column::Length);
        assert_eq!(
            wanted(&s),
            [
                Ask::Length(video.path.clone()),
                Ask::Length(audio.path.clone())
            ],
            "videos and audio files, in row order"
        );
        s.details
            .insert(video.path.clone(), Detail::Length(Some(12)));
        assert_eq!(
            wanted(&s),
            [Ask::Length(audio.path.clone())],
            "a row the map holds is not asked for again"
        );

        s.columns.push(Column::Items);
        assert_eq!(
            wanted(&s),
            [
                Ask::Items(folder.path.clone()),
                Ask::Length(audio.path.clone())
            ],
            "a folder asks for its items"
        );

        s.visible = 3..4;
        assert!(wanted(&s).is_empty(), "a row scrolled out is not read");

        s.visible = 0..s.entries.len();
        s.layout = Layout::Grid;
        assert!(wanted(&s).is_empty(), "the grid reads no details");
    }
}
