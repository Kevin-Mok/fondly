//! `FONDLY_BENCH=1`: the measurements `scripts/bench.sh` reads, as a small state machine.
//!
//! Polls happen for other wake-ups too, so every wait compares an `Instant` against a deadline
//! instead of counting polls. A step that misses its 60 s deadline prints `bench: <step> timed
//! out` to stderr and is skipped without a number.
use fondly::state::State;
use fondly::types::{Action, Entry, Kind, Slot, Want};
use fondly::zoom;
use rune::{PresentedOutcome, Tx};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const STEP_LIMIT: Duration = Duration::from_secs(60);
const READY_WAIT: Duration = Duration::from_secs(10);
const WAIT_POLL: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    First,
    Warm,
    Preload,
    NextPreloaded,
    PrevPreloaded,
    NextCold,
    PrevCold,
    Settle,
    Done,
}

struct Nav {
    name: &'static str,
    start: Instant,
    next: Phase,
    target: Option<Arc<Path>>,
    /// The `after_presented` callback is registered once the cold target's slot is ready.
    armed: bool,
}

struct Bench {
    phase: Phase,
    deadline: Instant,
    previews: bool,
    sharp: bool,
    nav: Option<Nav>,
    settle: Option<Instant>,
}

static BENCH: OnceLock<Mutex<Bench>> = OnceLock::new();
static BENCH_BOOT: OnceLock<Instant> = OnceLock::new();

fn bench_lock() -> std::sync::MutexGuard<'static, Bench> {
    BENCH
        .get_or_init(|| {
            Mutex::new(Bench {
                phase: Phase::First,
                deadline: Instant::now() + STEP_LIMIT,
                previews: false,
                sharp: false,
                nav: None,
                settle: None,
            })
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Called once before Rune starts, so every number counts from process start.
pub fn set_boot(boot: Instant) {
    let _ = BENCH_BOOT.set(boot);
}

fn millis() -> f64 {
    BENCH_BOOT
        .get()
        .map_or(0.0, |boot| boot.elapsed().as_secs_f64() * 1000.0)
}

fn print(name: &str, value: f64) {
    // One decimal: a single frame is 16.7 ms.
    println!("{name} {value:.1}");
}

fn timed_out(name: &str) {
    eprintln!("bench: {name} timed out");
}

/// Entries on screen, or `None` before the first layout reports a range.
fn visible(s: &State) -> Option<&[Entry]> {
    if s.entries.is_empty() {
        return Some(&[]);
    }
    if s.visible.is_empty() {
        return None;
    }
    s.entries.get(s.visible.clone())
}

fn slot<'a>(s: &'a State, entry: &Entry, want: Option<Want>) -> Option<&'a Slot> {
    s.slots
        .iter()
        .find(|((path, slot_want), _)| {
            path.as_ref() == entry.path.as_ref()
                && match want {
                    Some(want) => *slot_want == want,
                    None => matches!(slot_want, Want::Thumb(_)),
                }
        })
        .map(|(_, slot)| slot)
}

/// A 0-byte file and a failed decode are finished too, or the bench would never end.
fn finished(s: &State, entry: &Entry, want: Option<Want>) -> bool {
    entry.size == 0
        || matches!(
            slot(s, entry, want),
            Some(Slot::Ready(_)) | Some(Slot::Failed(_))
        )
}

fn any_visible(s: &State, want: Option<Want>) -> bool {
    visible(s).is_some_and(|entries| entries.iter().all(|e| finished(s, e, want)))
}

fn visible_have_previews(s: &State) -> bool {
    any_visible(s, None)
}

fn visible_slots_ready(s: &State, want: Want) -> bool {
    any_visible(s, Some(want))
}

fn grid_want(s: &State) -> Want {
    zoom::want_for(s.cell, s.scale)
}

/// The viewer's window-size want, as `State::jobs` builds it.
fn viewer_want(s: &State) -> Want {
    let longest = s.win[0].max(s.win[1]);
    Want::Px(((longest * s.scale).ceil() as u32).max(1))
}

fn neighbour_finished(s: &State, index: usize, want: Want) -> bool {
    match s.entries.get(index) {
        None => true,
        Some(entry) => finished(s, entry, Some(want)),
    }
}

/// The image nearest the middle of the list, with a neighbour on each side, so both
/// measurements exist.
fn middle_image(s: &State) -> Option<usize> {
    let len = s.entries.len();
    if len < 3 {
        return None;
    }
    let mid = len / 2;
    (mid..len).chain((0..mid).rev()).find(|&i| {
        i > 0
            && i + 1 < len
            && s.entries[i].kind == Kind::Image
            && s.entries[i].size > 0
            && s.entries[i - 1].size > 0
            && s.entries[i + 1].size > 0
    })
}

/// An image with no window-size slot yet and not already known to fail, in the direction of
/// travel.
fn cold_image(s: &State, forward: bool) -> Option<usize> {
    let want = viewer_want(s);
    let len = s.entries.len();
    let current = s.selected;
    let candidates: Vec<usize> = if forward {
        ((current + 1)..len).chain(0..current).collect()
    } else {
        ((0..current).rev()).chain((current + 1)..len).collect()
    };
    candidates.into_iter().find(|&i| {
        let entry = &s.entries[i];
        entry.kind == Kind::Image
            && entry.size > 0
            && !s.slots.contains_key(&(entry.path.clone(), want))
            && !s.slots.iter().any(|((path, _), slot)| {
                path.as_ref() == entry.path.as_ref() && matches!(slot, Slot::Failed(_))
            })
    })
}

fn begin_nav(
    s: &mut State,
    tx: &mut Tx,
    name: &'static str,
    next: Phase,
    action: Action,
    target: Option<Arc<Path>>,
    armed: bool,
) {
    let mut bench = bench_lock();
    bench.nav = Some(Nav {
        name,
        start: Instant::now(),
        next,
        target,
        armed,
    });
    drop(bench);
    s.apply(action, tx);
    if armed {
        tx.after_presented(on_nav_presented);
        // Force the frame that shows the now-ready slot, so the measurement cannot wait on an
        // idle window for a redraw that never comes.
        tx.instant();
    }
}

fn on_first_frame(_s: &mut State, outcome: PresentedOutcome, tx: &mut Tx) {
    if outcome.is_discarded() {
        tx.after_presented(on_first_frame);
        return;
    }
    print("first-frame", millis());
}

fn on_nav_presented(s: &mut State, outcome: PresentedOutcome, tx: &mut Tx) {
    if outcome.is_discarded() {
        tx.after_presented(on_nav_presented);
        return;
    }
    let nav = bench_lock().nav.take();
    let Some(nav) = nav else {
        return;
    };
    print(nav.name, nav.start.elapsed().as_secs_f64() * 1000.0);
    let mut bench = bench_lock();
    bench.phase = nav.next;
    if nav.next == Phase::Settle {
        drop(bench);
        // Back to the grid, then its very end, before the 10 s RAM settle.
        s.apply(Action::Back, tx);
        s.apply(Action::Last, tx);
        let mut bench = bench_lock();
        bench.settle = Some(Instant::now());
    }
}

pub fn poll(s: &mut State, _clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut arm = false;
    let mut done = false;
    let mut settle_now = false;
    let mut wake = None;
    let mut prints: Vec<(&'static str, f64)> = Vec::new();
    let mut timeouts: Vec<&'static str> = Vec::new();
    {
        let mut bench = bench_lock();
        let now = Instant::now();
        match bench.phase {
            Phase::First => {
                bench.phase = Phase::Warm;
                bench.deadline = now + STEP_LIMIT;
                drop(bench);
                tx.after_presented(on_first_frame);
                return true;
            }
            Phase::Warm => {
                if !bench.previews && visible_have_previews(s) {
                    bench.previews = true;
                    prints.push(("previews", millis()));
                }
                if !bench.sharp && visible_slots_ready(s, grid_want(s)) {
                    bench.sharp = true;
                    prints.push(("sharp", millis()));
                }
                if bench.previews && bench.sharp {
                    match middle_image(s) {
                        Some(mid) => {
                            bench.phase = Phase::Preload;
                            bench.deadline = now + STEP_LIMIT;
                            drop(bench);
                            s.apply(Action::Select(mid), tx);
                            s.apply(Action::Open, tx);
                            changed = true;
                        }
                        None => {
                            bench.phase = Phase::PrevPreloaded;
                            bench.deadline = now + STEP_LIMIT;
                            timeouts.push("next-preloaded");
                        }
                    }
                } else if now >= bench.deadline {
                    if !bench.previews {
                        bench.previews = true;
                        timeouts.push("previews");
                    }
                    if !bench.sharp {
                        bench.sharp = true;
                        timeouts.push("sharp");
                    }
                } else {
                    wake = Some(WAIT_POLL);
                }
            }
            Phase::Preload => {
                let want = viewer_want(s);
                let next_ok = neighbour_finished(s, s.selected + 1, want);
                let prev_ok = s.selected == 0 || neighbour_finished(s, s.selected - 1, want);
                if next_ok && prev_ok {
                    bench.phase = Phase::NextPreloaded;
                    bench.deadline = now + STEP_LIMIT;
                    drop(bench);
                    begin_nav(
                        s,
                        tx,
                        "next-preloaded",
                        Phase::PrevPreloaded,
                        Action::Move(1),
                        None,
                        true,
                    );
                    changed = true;
                } else if now >= bench.deadline {
                    bench.phase = Phase::PrevPreloaded;
                    bench.deadline = now + STEP_LIMIT;
                    timeouts.push("next-preloaded");
                } else {
                    wake = Some(WAIT_POLL);
                }
            }
            Phase::NextPreloaded | Phase::PrevPreloaded => {
                let pending = bench
                    .nav
                    .as_ref()
                    .map(|nav| (nav.name, nav.start, nav.next));
                if let Some((name, start, next)) = pending {
                    if now.duration_since(start) >= STEP_LIMIT {
                        timeouts.push(name);
                        bench.phase = next;
                        bench.nav = None;
                        bench.deadline = now + STEP_LIMIT;
                    } else {
                        wake = Some(WAIT_POLL);
                    }
                } else {
                    let (name, next, action) = if bench.phase == Phase::NextPreloaded {
                        ("next-preloaded", Phase::PrevPreloaded, Action::Move(1))
                    } else {
                        ("prev-preloaded", Phase::NextCold, Action::Move(-1))
                    };
                    bench.deadline = now + STEP_LIMIT;
                    drop(bench);
                    begin_nav(s, tx, name, next, action, None, true);
                    changed = true;
                }
            }
            Phase::NextCold | Phase::PrevCold => {
                let forward = bench.phase == Phase::NextCold;
                let name = if forward { "next-cold" } else { "prev-cold" };
                let next = if forward {
                    Phase::PrevCold
                } else {
                    Phase::Settle
                };
                let pending = bench
                    .nav
                    .as_ref()
                    .map(|nav| (nav.name, nav.start, nav.armed, nav.target.clone(), nav.next));
                if let Some((pending_name, start, armed, target, pending_next)) = pending {
                    let want = viewer_want(s);
                    let slot = target
                        .as_ref()
                        .and_then(|path| s.slots.get(&(path.clone(), want)));
                    if now.duration_since(start) >= STEP_LIMIT {
                        timeouts.push(pending_name);
                        bench.phase = pending_next;
                        bench.nav = None;
                        bench.deadline = now + STEP_LIMIT;
                    } else if armed {
                        wake = Some(WAIT_POLL);
                    } else if let Some(Slot::Ready(_)) = slot {
                        if let Some(nav) = &mut bench.nav {
                            nav.armed = true;
                        }
                        arm = true;
                    } else if let Some(Slot::Failed(_)) = slot {
                        // A broken photo is skipped, not measured: try the next cold one.
                        bench.nav = None;
                        bench.deadline = now + STEP_LIMIT;
                    } else {
                        wake = Some(WAIT_POLL);
                    }
                } else if now >= bench.deadline {
                    timeouts.push(name);
                    bench.phase = next;
                    bench.deadline = now + STEP_LIMIT;
                } else {
                    match cold_image(s, forward) {
                        Some(index) => {
                            let target = s.entries[index].path.clone();
                            bench.phase = if forward {
                                Phase::NextCold
                            } else {
                                Phase::PrevCold
                            };
                            bench.deadline = now + STEP_LIMIT;
                            drop(bench);
                            begin_nav(
                                s,
                                tx,
                                name,
                                next,
                                Action::Select(index),
                                Some(target),
                                false,
                            );
                            changed = true;
                        }
                        None => {
                            timeouts.push(name);
                            bench.phase = next;
                            bench.deadline = now + STEP_LIMIT;
                        }
                    }
                }
            }
            Phase::Settle => {
                let elapsed = bench.settle.map_or(Duration::ZERO, |start| now - start);
                if elapsed >= READY_WAIT {
                    bench.phase = Phase::Done;
                    done = true;
                    prints.push(("ready", millis()));
                } else {
                    wake = Some(READY_WAIT - elapsed);
                }
            }
            Phase::Done => done = true,
        }
    }
    {
        let mut bench = bench_lock();
        if bench.phase == Phase::Settle && bench.settle.is_none() {
            bench.settle = Some(Instant::now());
            settle_now = true;
        }
    }
    if settle_now {
        // Back to the grid, then its very end, before the 10 s RAM settle.
        s.apply(Action::Back, tx);
        s.apply(Action::Last, tx);
        changed = true;
    }
    if !done && !changed && !arm && wake.is_none() {
        // A timed-out or skipped step still has to reach the next one.
        wake = Some(WAIT_POLL);
    }
    for (name, value) in prints {
        print(name, value);
    }
    for name in timeouts {
        timed_out(name);
    }
    if arm {
        tx.after_presented(on_nav_presented);
        // Force the frame that shows the now-ready slot, so the measurement cannot wait on an
        // idle window for a redraw that never comes.
        tx.instant();
    }
    if let Some(wait) = wake {
        tx.wake_after(wait);
    }
    changed || arm
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Pixels;
    use std::path::PathBuf;

    fn entry(name: &str, size: u64) -> Entry {
        Entry {
            path: Arc::from(Path::new(name)),
            name: Arc::from(name),
            kind: Kind::Image,
            mtime: 0,
            taken: 0,
            size,
            created: None,
        }
    }

    fn entry_of(name: &str, size: u64, kind: Kind) -> Entry {
        Entry {
            kind,
            ..entry(name, size)
        }
    }

    fn state(entries: Vec<Entry>, visible: std::ops::Range<usize>) -> State {
        let mut s = State::new(PathBuf::from("/tmp/fondly-bench"));
        s.entries = entries;
        s.visible = visible;
        s
    }

    fn ready_slot() -> Slot {
        Slot::Ready(Pixels::from_rgba(2, 2, vec![0; 16]))
    }

    #[test]
    fn an_empty_visible_range_with_entries_is_not_ready() {
        let s = state(vec![entry("a.jpg", 10)], 0..0);
        assert!(!visible_slots_ready(
            &s,
            Want::Thumb(fondly::types::Tier::XLarge)
        ));
        assert!(!visible_have_previews(&s));
    }

    #[test]
    fn failed_slots_and_empty_files_count_as_finished() {
        let mut s = state(vec![entry("a.jpg", 10), entry("empty.jpg", 0)], 0..2);
        let want = Want::Thumb(fondly::types::Tier::XLarge);
        s.slots.insert(
            (s.entries[0].path.clone(), want),
            Slot::Failed("bad bytes".into()),
        );
        assert!(visible_slots_ready(&s, want));
        assert!(visible_have_previews(&s));
    }

    #[test]
    fn a_ready_thumb_preview_is_enough_for_previews() {
        let mut s = state(vec![entry("a.jpg", 10)], 0..1);
        let preview = Want::Thumb(fondly::types::Tier::Normal);
        s.slots
            .insert((s.entries[0].path.clone(), preview), ready_slot());
        assert!(visible_have_previews(&s));
        assert!(!visible_slots_ready(
            &s,
            Want::Thumb(fondly::types::Tier::XLarge)
        ));
    }

    #[test]
    fn a_cold_jump_skips_videos_empty_files_and_known_failures() {
        let entries = vec![
            entry("start.jpg", 10),
            entry_of("clip.mp4", 10, Kind::Video),
            entry("empty.jpg", 0),
            entry("broken.jpg", 10),
            entry("next.jpg", 10),
        ];
        let mut s = state(entries, 0..5);
        let want = viewer_want(&s);
        s.slots.insert(
            (s.entries[3].path.clone(), want),
            Slot::Failed("bad bytes".into()),
        );
        assert_eq!(cold_image(&s, true), Some(4));
    }
}
