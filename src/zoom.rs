//! Pure zoom and pan math. Card S3.
use crate::types::{Tier, Want};

pub const MIN_CELL: f32 = 96.0;
pub const DEFAULT_CELL: f32 = 200.0;
const STEP: f32 = 1.2;

/// One zoom step: x1.2 or /1.2, clamped to `MIN_CELL..=max`.
pub fn step(cell: f32, up: bool, max: f32) -> f32 {
    let next = if up { cell * STEP } else { cell / STEP };
    next.clamp(MIN_CELL, max.max(MIN_CELL))
}

/// Smallest tier >= `cell * scale`, else `Px` rounded up to a multiple of 256.
pub fn want_for(cell: f32, scale: f32) -> Want {
    let target = cell * scale;
    for tier in [Tier::Normal, Tier::Large, Tier::XLarge, Tier::XxLarge] {
        if tier as u32 as f32 >= target {
            return Want::Thumb(tier);
        }
    }
    let px = (target / 256.0).ceil() * 256.0;
    Want::Px(px as u32)
}

/// Viewer position. `zoom` 1.0 fits the window. `pan` is in points from the centred position.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub zoom: f32,
    pub pan: [f32; 2],
    pub quarter_turns: u8,
}

impl Default for View {
    fn default() -> Self {
        View {
            zoom: 1.0,
            pan: [0.0, 0.0],
            quarter_turns: 0,
        }
    }
}

/// Zooms by `factor`, keeping the image point under `pointer` still.
pub fn zoom_at(v: View, factor: f32, pointer: [f32; 2], win: [f32; 2], img: [f32; 2]) -> View {
    let dims = turned(img, v.quarter_turns);
    let fit = fit_scale(win, dims);
    let zoom = v.zoom * factor;
    let mut next = View {
        zoom,
        pan: [0.0; 2],
        quarter_turns: v.quarter_turns,
    };
    for i in 0..2 {
        let before = fit * v.zoom * dims[i];
        let after = fit * zoom * dims[i];
        if before <= 0.0 {
            continue;
        }
        // The image point under the pointer, in units of the displayed image.
        let u = (pointer[i] - win[i] / 2.0 - v.pan[i]) / before;
        next.pan[i] = pointer[i] - win[i] / 2.0 - u * after;
        // Never show empty space on an axis where the image is larger than the window.
        let limit = ((after - win[i]) / 2.0).max(0.0);
        next.pan[i] = next.pan[i].clamp(-limit, limit);
    }
    next
}

/// One image pixel per device pixel.
pub fn actual_size(v: View, win: [f32; 2], img: [f32; 2], scale: f32) -> View {
    let dims = turned(img, v.quarter_turns);
    let fit = fit_scale(win, dims);
    View {
        zoom: 1.0 / (fit * scale),
        pan: [0.0, 0.0],
        quarter_turns: v.quarter_turns,
    }
}

/// Upright image size in points: an odd quarter turn swaps the sides.
fn turned(img: [f32; 2], quarter_turns: u8) -> [f32; 2] {
    if quarter_turns % 2 == 1 {
        [img[1], img[0]]
    } else {
        img
    }
}

/// Scale that fits the upright image inside the window at `zoom` 1.0.
fn fit_scale(win: [f32; 2], dims: [f32; 2]) -> f32 {
    (win[0] / dims[0]).min(win[1] / dims[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Tier;

    /// Displayed image size in points, from the documented `View` rule alone.
    fn shown(v: &View, win: [f32; 2], img: [f32; 2]) -> [f32; 2] {
        let (iw, ih) = if v.quarter_turns % 2 == 1 {
            (img[1], img[0])
        } else {
            (img[0], img[1])
        };
        let fit = (win[0] / iw).min(win[1] / ih);
        [fit * v.zoom * iw, fit * v.zoom * ih]
    }

    /// The window point that shows the same image pixel before and after.
    fn under_pointer(v: &View, next: &View, p: [f32; 2], win: [f32; 2], img: [f32; 2]) -> [f32; 2] {
        let d0 = shown(v, win, img);
        let d1 = shown(next, win, img);
        let mut out = [0.0; 2];
        for i in 0..2 {
            let u = (p[i] - win[i] / 2.0 - v.pan[i]) / d0[i];
            out[i] = win[i] / 2.0 + next.pan[i] + u * d1[i];
        }
        out
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn twenty_steps_there_and_back() {
        let max = 8_000.0;
        let mut cell = DEFAULT_CELL;
        for _ in 0..20 {
            cell = step(cell, true, max);
        }
        assert!(cell < max, "test must not clamp: {cell}");
        for _ in 0..20 {
            cell = step(cell, false, max);
        }
        assert!((cell - DEFAULT_CELL).abs() < 0.01, "{cell}");
    }

    #[test]
    fn step_stops_at_min_and_max() {
        assert_eq!(step(MIN_CELL, false, 8_000.0), MIN_CELL);
        assert_eq!(step(MIN_CELL * 0.4, false, 8_000.0), MIN_CELL);
        assert_eq!(step(700.0, true, 700.0), 700.0);
        assert_eq!(step(1_000.0, true, 700.0), 700.0);
        assert_eq!(step(700.0, false, 700.0), 700.0 / 1.2);
    }

    #[test]
    fn want_for_picks_the_smallest_covering_tier() {
        assert_eq!(want_for(200.0, 1.4), Want::Thumb(Tier::XLarge));
        assert_eq!(want_for(50.0, 1.0), Want::Thumb(Tier::Normal));
        assert_eq!(want_for(200.0, 1.0), Want::Thumb(Tier::Large));
        assert_eq!(want_for(1_024.0, 1.0), Want::Thumb(Tier::XxLarge));
    }

    #[test]
    fn want_for_rounds_px_up_to_256() {
        assert_eq!(want_for(900.0, 1.4), Want::Px(1280));
        assert_eq!(want_for(1_025.0, 1.0), Want::Px(1280));
        assert_eq!(want_for(2_000.0, 1.0), Want::Px(2048));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let win = [1_000.0, 800.0];
        let img = [1_000.0, 800.0];
        let p = [700.0, 600.0];
        let before = View::default();
        let after = zoom_at(before, 1.5, p, win, img);
        let moved = under_pointer(&before, &after, p, win, img);
        assert!(approx(moved[0], p[0]), "{moved:?}");
        assert!(approx(moved[1], p[1]), "{moved:?}");
    }

    #[test]
    fn pan_never_leaves_empty_space() {
        let win = [800.0, 600.0];
        let img = [4_000.0, 3_000.0];
        for turns in [0u8, 1] {
            let mut v = View {
                quarter_turns: turns,
                ..Default::default()
            };
            assert_eq!(v.pan, [0.0, 0.0], "fit starts centered");
            for p in [[0.0, 0.0], [800.0, 600.0], [800.0, 0.0], [0.0, 600.0]] {
                v = zoom_at(v, 1.6, p, win, img);
                let d = shown(&v, win, img);
                for i in 0..2 {
                    let limit = ((d[i] - win[i]) / 2.0).max(0.0);
                    assert!(
                        v.pan[i].abs() <= limit + 0.01,
                        "turns {turns} axis {i}: pan {:?} limit {limit}",
                        v.pan
                    );
                }
            }
        }
    }

    #[test]
    fn odd_quarter_turns_swap_width_and_height() {
        let win = [1_000.0, 800.0];
        let img = [640.0, 480.0];
        let swapped = [480.0, 640.0];
        let p = [700.0, 600.0];
        let turned = zoom_at(
            View {
                quarter_turns: 1,
                ..Default::default()
            },
            1.5,
            p,
            win,
            img,
        );
        let plain = zoom_at(View::default(), 1.5, p, win, swapped);
        assert!(approx(turned.zoom, plain.zoom));
        assert!(approx(turned.pan[0], plain.pan[0]) && approx(turned.pan[1], plain.pan[1]));

        let a = actual_size(
            View {
                quarter_turns: 1,
                ..Default::default()
            },
            win,
            img,
            1.0,
        );
        let b = actual_size(View::default(), win, swapped, 1.0);
        assert!(approx(a.zoom, b.zoom), "{} vs {}", a.zoom, b.zoom);
    }

    #[test]
    fn actual_size_is_one_image_pixel_per_device_pixel() {
        let win = [1_000.0, 800.0];
        let img = [4_000.0, 3_000.0];
        let v = actual_size(View::default(), win, img, 2.0);
        let d = shown(&v, win, img);
        let device_per_image = d[0] / img[0] * 2.0;
        assert!(approx(device_per_image, 1.0), "{device_per_image}");
        assert_eq!(v.pan, [0.0, 0.0]);
    }
}
