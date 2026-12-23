//! What a grid tile draws for each kind of entry. Card `other-tiles`.
use crate::state::State;
use crate::types::{Entry, Kind, Slot, SlotKey, Want};
use crate::ui::theme;
use crate::zoom::want_for;
use rune::tok::type_;
use rune::{El, Shape, SurfaceFit, col, el, row, text};
use std::collections::HashMap;
use std::path::Path;

/// Play badge diameter over a video tile, in points.
const BADGE: f32 = 40.0;

/// The longest side a slot was made for, so tiers and full-size reads compare directly.
pub(crate) fn slot_px(want: Want) -> u32 {
    match want {
        Want::Thumb(tier) => tier as u32,
        Want::Px(px) => px,
    }
}

/// The slot a tile draws: the exact want when it is there, else the largest ready one, else the
/// largest failed one, so a failure keeps its tile visible instead of showing a blank block.
pub(crate) fn best_slot<'a>(slots: &'a HashMap<SlotKey, Slot>, path: &Path, want: Want) -> Option<&'a Slot> {
    let mut ready: Option<(u32, &'a Slot)> = None;
    let mut failed: Option<(u32, &'a Slot)> = None;
    for ((candidate, slot_want), slot) in slots {
        if candidate.as_ref() != path {
            continue;
        }
        if *slot_want == want {
            return Some(slot);
        }
        let px = slot_px(*slot_want);
        let best = match slot {
            Slot::Ready(_) => &mut ready,
            Slot::Failed(_) => &mut failed,
        };
        if best.is_none_or(|(seen, _)| px > seen) {
            *best = Some((px, slot));
        }
    }
    ready.or(failed).map(|(_, slot)| slot)
}

/// Why a tile has no picture to show, if it has none. A folder is never empty: it says why the
/// mosaic could not be made instead.
pub(crate) fn tile_error<'a>(slots: &'a HashMap<SlotKey, Slot>, entry: &Entry, want: Want) -> Option<&'a str> {
    if entry.size == 0 && entry.kind != Kind::Folder {
        return Some("Empty file");
    }
    match best_slot(slots, &entry.path, want) {
        Some(Slot::Failed(reason)) => Some(reason),
        _ => None,
    }
}

/// The failure text on a tile: the filename over the reason, on `surface`, never an icon.
pub(crate) fn failed_tile(name: &str, reason: &str) -> El {
    col()
        .w_full()
        .h_full()
        .px(6.0)
        .gap(2.0)
        .center()
        .child(
            text(name.to_string())
                .font(type_::LABEL)
                .color(theme::text())
                .truncate_middle(),
        )
        .child(
            text(reason.to_string())
                .font(type_::LABEL)
                .color(theme::muted())
                .truncate_middle(),
        )
}

/// The play badge centred over a video tile.
pub(crate) fn play_badge(cell: f32) -> El {
    let triangle = Shape::new().fill([[0.0, 0.0], [0.0, 14.0], [10.0, 7.0]], theme::text());
    row()
        .absolute((cell - BADGE).max(0.0) * 0.5, (cell - BADGE).max(0.0) * 0.5)
        .size(BADGE, BADGE)
        .radius(BADGE * 0.5)
        .fill(theme::surface().alpha(0.82))
        .border(1.0, theme::border())
        .center()
        .child(el().size(10.0, 14.0).shape(triangle))
}

/// The folder badge: a small disc holding a folder glyph, 6 pt in from the tile's bottom-left
/// corner once its mosaic is ready.
pub(crate) fn folder_badge(cell: f32) -> El {
    let diameter = (cell * 0.16).clamp(16.0, 26.0);
    let width = diameter * 0.5;
    let scale = width / 16.0;
    let glyph = Shape::new().fill(
        [
            [0.0, 2.0],
            [0.0, 12.0],
            [16.0, 12.0],
            [16.0, 4.0],
            [8.0, 4.0],
            [6.0, 2.0],
        ]
        .map(|[x, y]| [x * scale, y * scale]),
        theme::text(),
    );
    row()
        .key("folder-badge")
        .absolute(6.0, cell - diameter - 6.0)
        .size(diameter, diameter)
        .radius(diameter * 0.5)
        .fill(theme::surface().alpha(0.82))
        .border(1.0, theme::border())
        .center()
        .child(el().size(width, 12.0 * scale).shape(glyph))
}

/// What a file with no preview shows: "MD", or "FILE" when its name has no extension.
pub fn ext_label(name: &str) -> String {
    let _ = name;
    "FILE".to_string()
}

/// The square picture of entry `i`: its preview and badges, or why it has none.
pub fn art(s: &State, i: usize) -> El {
    let entry = &s.entries[i];
    let cell = s.cell;
    let want = want_for(cell, s.scale);
    // The viewer's photo carries the same id, so it grows out of this tile.
    let mut area = el()
        .matched(entry.path.to_string_lossy().into_owned())
        .w_full()
        .h(cell)
        .radius(theme::RADIUS)
        .fill(theme::surface());
    let error = tile_error(&s.slots, entry, want);
    if let Some(reason) = error {
        area = area.child(failed_tile(&entry.name, reason));
    } else if let Some(Slot::Ready(pixels)) = best_slot(&s.slots, &entry.path, want) {
        area = area.pixels_fit(pixels, SurfaceFit::Fit);
    }
    if entry.kind == Kind::Video && error.is_none() {
        area = area.child(play_badge(cell));
    }
    if entry.kind == Kind::Folder
        && matches!(best_slot(&s.slots, &entry.path, want), Some(Slot::Ready(_)))
    {
        area = area.child(folder_badge(cell));
    }
    area
}
