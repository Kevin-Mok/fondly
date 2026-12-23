//! A folder mosaic: the panes a folder tile is split into, and the image that fills them.

use crate::thumbs::Rgba;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// One pane of a folder mosaic as fractions of the tile side. `x` and `y` are its top corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The most photos one mosaic shows.
pub const MAX_SAMPLES: usize = 5;
/// The gap between panes, as a fraction of the tile side.
pub const SEAM: f32 = 1.0 / 96.0;

/// FNV-1a 64 over the path's bytes.
pub fn seed(path: &Path) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_os_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Indices of `min(len, count)` samples spread over `0..len`, first and last included.
pub fn pick(len: usize, count: usize) -> Vec<usize> {
    let k = len.min(count);
    match k {
        0 => Vec::new(),
        1 => vec![0],
        _ => (0..k)
            .map(|i| (i * (len - 1) * 2 + (k - 1)) / (2 * (k - 1)))
            .collect(),
    }
}

/// The pane of each sample. `aspects[i]` is sample `i`'s width over its height.
pub fn layout(aspects: &[f32], seed: u64) -> Vec<Pane> {
    let n = aspects.len().min(MAX_SAMPLES);
    if n == 0 {
        return Vec::new();
    }
    let aspects: Vec<f32> = aspects[..n]
        .iter()
        .map(|a| if *a > 0.0 { *a } else { 1.0 })
        .collect();
    if n <= 2 {
        return layout_small(&aspects, seed);
    }
    let panes = layout_base(n, seed);
    assign(&panes, &aspects)
}

/// One or two samples: the layout already follows the sample order.
fn layout_small(aspects: &[f32], seed: u64) -> Vec<Pane> {
    if aspects.len() == 1 {
        return vec![Pane {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }];
    }
    let first = if aspects[0] >= 1.0 {
        Pane {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 0.5,
        }
    } else {
        Pane {
            x: 0.0,
            y: 0.0,
            w: 0.5,
            h: 1.0,
        }
    };
    let second = if aspects[1] >= 1.0 {
        Pane {
            x: 0.0,
            y: 0.5,
            w: 1.0,
            h: 0.5,
        }
    } else {
        Pane {
            x: 0.5,
            y: 0.0,
            w: 0.5,
            h: 1.0,
        }
    };
    if (aspects[0] >= 1.0) == (aspects[1] >= 1.0) {
        return vec![first, second];
    }
    // Mixed: the portrait sample takes 0.4 and the landscape sample 0.6.
    let portrait_on_the_left = seed.is_multiple_of(2);
    let portrait = if portrait_on_the_left {
        Pane {
            x: 0.0,
            y: 0.0,
            w: 0.4,
            h: 1.0,
        }
    } else {
        Pane {
            x: 0.6,
            y: 0.0,
            w: 0.4,
            h: 1.0,
        }
    };
    let landscape = if portrait_on_the_left {
        Pane {
            x: 0.4,
            y: 0.0,
            w: 0.6,
            h: 1.0,
        }
    } else {
        Pane {
            x: 0.0,
            y: 0.0,
            w: 0.6,
            h: 1.0,
        }
    };
    if aspects[0] < 1.0 {
        vec![portrait, landscape]
    } else {
        vec![landscape, portrait]
    }
}

/// Three to five samples, in geometry order.
fn layout_base(n: usize, seed: u64) -> Vec<Pane> {
    let v = seed % 4;
    let mut panes = match n {
        3 => vec![
            Pane {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            Pane {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 0.5,
            },
            Pane {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
        ],
        4 => {
            if v < 2 {
                let third = 1.0 / 3.0;
                let two_thirds = 2.0 / 3.0;
                vec![
                    Pane {
                        x: 0.0,
                        y: 0.0,
                        w: two_thirds,
                        h: two_thirds,
                    },
                    Pane {
                        x: two_thirds,
                        y: 0.0,
                        w: third,
                        h: two_thirds,
                    },
                    Pane {
                        x: 0.0,
                        y: two_thirds,
                        w: two_thirds,
                        h: third,
                    },
                    Pane {
                        x: two_thirds,
                        y: two_thirds,
                        w: third,
                        h: third,
                    },
                ]
            } else {
                vec![
                    Pane {
                        x: 0.0,
                        y: 0.0,
                        w: 1.0 / 3.0,
                        h: 1.0,
                    },
                    Pane {
                        x: 1.0 / 3.0,
                        y: 0.0,
                        w: 2.0 / 3.0,
                        h: 1.0 / 3.0,
                    },
                    Pane {
                        x: 1.0 / 3.0,
                        y: 1.0 / 3.0,
                        w: 2.0 / 3.0,
                        h: 1.0 / 3.0,
                    },
                    Pane {
                        x: 1.0 / 3.0,
                        y: 2.0 / 3.0,
                        w: 2.0 / 3.0,
                        h: 1.0 / 3.0,
                    },
                ]
            }
        }
        5 => vec![
            Pane {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 2.0 / 3.0,
            },
            Pane {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0 / 3.0,
            },
            Pane {
                x: 0.5,
                y: 1.0 / 3.0,
                w: 0.5,
                h: 1.0 / 3.0,
            },
            Pane {
                x: 0.0,
                y: 2.0 / 3.0,
                w: 0.5,
                h: 1.0 / 3.0,
            },
            Pane {
                x: 0.5,
                y: 2.0 / 3.0,
                w: 0.5,
                h: 1.0 / 3.0,
            },
        ],
        _ => Vec::new(),
    };
    if n == 4 {
        if v % 2 == 1 {
            mirror(&mut panes);
        }
        return panes;
    }
    if v == 1 || v == 3 {
        mirror(&mut panes);
    }
    if v == 2 || v == 3 {
        transpose(&mut panes);
    }
    panes
}

fn mirror(panes: &mut [Pane]) {
    for pane in panes.iter_mut() {
        pane.x = 1.0 - pane.x - pane.w;
    }
}

fn transpose(panes: &mut [Pane]) {
    for pane in panes.iter_mut() {
        let (x, y, w, h) = (pane.x, pane.y, pane.w, pane.h);
        pane.x = y;
        pane.y = x;
        pane.w = h;
        pane.h = w;
    }
}

/// Panes in sample order: each pane takes the sample whose `ln(aspect)` is nearest.
fn assign(panes: &[Pane], aspects: &[f32]) -> Vec<Pane> {
    let mut out = vec![panes[0]; panes.len()];
    let mut used = vec![false; aspects.len()];
    for pane in panes {
        let target = (pane.w / pane.h).ln();
        let mut best = 0;
        let mut best_gap = f32::INFINITY;
        for (i, aspect) in aspects.iter().enumerate() {
            if used[i] {
                continue;
            }
            let gap = (aspect.ln() - target).abs();
            if gap < best_gap {
                best_gap = gap;
                best = i;
            }
        }
        used[best] = true;
        out[best] = *pane;
    }
    out
}

/// `src` scaled with a box filter to cover `w` by `h`, keeping the centre `w` by `h`.
pub fn cover(src: &Rgba, w: u32, h: u32) -> Rgba {
    let (sw, sh) = (src.0, src.1);
    if w == 0 || h == 0 || sw == 0 || sh == 0 {
        return (w, h, Vec::new());
    }
    let rgba = &src.2;
    let scale = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let tw = ((sw as f32 * scale).round() as u32).max(1);
    let th = ((sh as f32 * scale).round() as u32).max(1);
    let mut scaled = vec![0u8; (tw * th * 4) as usize];
    for y in 0..th {
        let top = y as f32 * sh as f32 / th as f32;
        let bottom = ((y + 1) as f32 * sh as f32 / th as f32)
            .max(top + 1.0)
            .min(sh as f32);
        let y0 = (top.floor() as u32).min(sh - 1);
        let y1 = (bottom.ceil() as u32).min(sh).max(y0 + 1);
        for x in 0..tw {
            let left = x as f32 * sw as f32 / tw as f32;
            let right = ((x + 1) as f32 * sw as f32 / tw as f32)
                .max(left + 1.0)
                .min(sw as f32);
            let x0 = (left.floor() as u32).min(sw - 1);
            let x1 = (right.ceil() as u32).min(sw).max(x0 + 1);
            let count = (x1 - x0) * (y1 - y0);
            let mut sums = [0u32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let at = ((sy * sw + sx) * 4) as usize;
                    for channel in 0..4 {
                        sums[channel] += u32::from(rgba[at + channel]);
                    }
                }
            }
            let at = ((y * tw + x) * 4) as usize;
            for channel in 0..4 {
                scaled[at + channel] = (sums[channel] / count) as u8;
            }
        }
    }
    let cw = w.min(tw);
    let ch = h.min(th);
    let left = (tw - cw) / 2;
    let top = (th - ch) / 2;
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..ch {
        for x in 0..cw {
            let from = (((top + y) * tw + (left + x)) * 4) as usize;
            let to = ((y * w + x) * 4) as usize;
            out[to..to + 4].copy_from_slice(&scaled[from..from + 4]);
        }
    }
    (w, h, out)
}

/// A `side` by `side` image with each sample in its pane and transparent seams. `None` with no sample.
pub fn compose(samples: &[Rgba], seed: u64, side: u32) -> Option<Rgba> {
    if samples.is_empty() || side == 0 {
        return None;
    }
    let n = samples.len().min(MAX_SAMPLES);
    let aspects: Vec<f32> = samples[..n]
        .iter()
        .map(|(w, h, _)| if *h == 0 { 1.0 } else { *w as f32 / *h as f32 })
        .collect();
    let panes = layout(&aspects, seed);
    let mut out = vec![0u8; (side * side * 4) as usize];
    for (sample, pane) in samples.iter().zip(panes.iter()) {
        let shrunk = shrink(*pane);
        let (x0, y0, x1, y1) = pixels(shrunk, side);
        let (pw, ph) = (x1 - x0, y1 - y0);
        let image = cover(sample, pw, ph);
        for y in 0..ph {
            for x in 0..pw {
                let from = ((y * pw + x) * 4) as usize;
                let to = (((y0 + y) * side + (x0 + x)) * 4) as usize;
                out[to..to + 4].copy_from_slice(&image.2[from..from + 4]);
            }
        }
    }
    Some((side, side, out))
}

/// A pane shrunk by half a seam on each side that is not on the tile edge.
fn shrink(pane: Pane) -> Pane {
    let half = SEAM / 2.0;
    let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
    let left = near(pane.x, 0.0);
    let top = near(pane.y, 0.0);
    let right = near(pane.x + pane.w, 1.0);
    let bottom = near(pane.y + pane.h, 1.0);
    Pane {
        x: if left { pane.x } else { pane.x + half },
        y: if top { pane.y } else { pane.y + half },
        w: pane.w - if left { 0.0 } else { half } - if right { 0.0 } else { half },
        h: pane.h - if top { 0.0 } else { half } - if bottom { 0.0 } else { half },
    }
}

/// The pane as whole pixels, clamped to the tile with at least one pixel on each side.
fn pixels(pane: Pane, side: u32) -> (u32, u32, u32, u32) {
    let fs = side as f32;
    let x0 = ((pane.x * fs).round().clamp(0.0, fs) as u32).min(side - 1);
    let y0 = ((pane.y * fs).round().clamp(0.0, fs) as u32).min(side - 1);
    let w = (pane.w * fs).round().max(1.0) as u32;
    let h = (pane.h * fs).round().max(1.0) as u32;
    let x1 = (x0 + w).min(side).max(x0 + 1);
    let y1 = (y0 + h).min(side).max(y0 + 1);
    (x0, y0, x1, y1)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn close(a: &Pane, b: &Pane) -> bool {
        (a.x - b.x).abs() < 1e-5
            && (a.y - b.y).abs() < 1e-5
            && (a.w - b.w).abs() < 1e-5
            && (a.h - b.h).abs() < 1e-5
    }

    fn pane(x: f32, y: f32, w: f32, h: f32) -> Pane {
        Pane { x, y, w, h }
    }

    fn area(p: &Pane) -> f32 {
        p.w * p.h
    }

    #[test]
    fn pick_spreads_samples_and_keeps_both_ends() {
        assert_eq!(pick(10, 5), vec![0, 2, 5, 7, 9]);
        let spread = pick(10, 3);
        assert_eq!(spread.first(), Some(&0));
        assert_eq!(spread.last(), Some(&9));
    }

    #[test]
    fn pick_caps_the_count_at_the_length() {
        assert_eq!(pick(3, 7), vec![0, 1, 2]);
        assert_eq!(pick(0, 4), Vec::<usize>::new());
        assert_eq!(pick(1, 5), vec![0]);
    }

    #[test]
    fn seed_is_stable_and_follows_the_path() {
        assert_eq!(seed(Path::new("/a/b")), 0x363e289cb38ee0cc);
        assert_eq!(seed(Path::new("/photos/a")), seed(Path::new("/photos/a")));
        assert_ne!(seed(Path::new("/photos/a")), seed(Path::new("/photos/b")));
    }

    #[test]
    fn layout_one_sample_fills_the_tile() {
        assert_eq!(layout(&[1.4], 7), vec![pane(0.0, 0.0, 1.0, 1.0)]);
    }

    #[test]
    fn layout_two_splits_by_orientation() {
        let rows = layout(&[2.0, 1.5], 0);
        assert!(close(&rows[0], &pane(0.0, 0.0, 1.0, 0.5)));
        assert!(close(&rows[1], &pane(0.0, 0.5, 1.0, 0.5)));

        let columns = layout(&[0.7, 0.5], 0);
        assert!(close(&columns[0], &pane(0.0, 0.0, 0.5, 1.0)));
        assert!(close(&columns[1], &pane(0.5, 0.0, 0.5, 1.0)));

        let mixed_left = layout(&[0.7, 2.0], 0);
        assert!(close(&mixed_left[0], &pane(0.0, 0.0, 0.4, 1.0)));
        assert!(close(&mixed_left[1], &pane(0.4, 0.0, 0.6, 1.0)));

        let mixed_right = layout(&[0.7, 2.0], 1);
        assert!(close(&mixed_right[0], &pane(0.6, 0.0, 0.4, 1.0)));
        assert!(close(&mixed_right[1], &pane(0.0, 0.0, 0.6, 1.0)));

        let mixed_flipped = layout(&[2.0, 0.7], 0);
        assert!(close(&mixed_flipped[0], &pane(0.4, 0.0, 0.6, 1.0)));
        assert!(close(&mixed_flipped[1], &pane(0.0, 0.0, 0.4, 1.0)));
    }

    #[test]
    fn layout_three_has_a_hero_in_four_variants() {
        let variants: Vec<Vec<Pane>> = (0..4).map(|seed| layout(&[1.0, 1.0, 1.0], seed)).collect();
        for i in 0..variants.len() {
            for j in (i + 1)..variants.len() {
                assert_ne!(
                    format!("{:?}", variants[i]),
                    format!("{:?}", variants[j]),
                    "seeds {i} and {j} look the same"
                );
            }
        }
        for variant in &variants {
            assert_eq!(variant.len(), 3);
            let heroes = variant
                .iter()
                .filter(|p| (area(p) - 0.5).abs() < 1e-5)
                .count();
            let quarters = variant
                .iter()
                .filter(|p| (area(p) - 0.25).abs() < 1e-5)
                .count();
            assert_eq!(heroes, 1, "one hero per variant: {variant:?}");
            assert_eq!(quarters, 2, "two quarters per variant: {variant:?}");
            assert!((variant.iter().map(area).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn layout_four_is_never_a_plain_two_by_two() {
        let plain = vec![
            pane(0.0, 0.0, 0.5, 0.5),
            pane(0.5, 0.0, 0.5, 0.5),
            pane(0.0, 0.5, 0.5, 0.5),
            pane(0.5, 0.5, 0.5, 0.5),
        ];
        let bento = vec![
            pane(0.0, 0.0, 2.0 / 3.0, 2.0 / 3.0),
            pane(2.0 / 3.0, 0.0, 1.0 / 3.0, 2.0 / 3.0),
            pane(0.0, 2.0 / 3.0, 2.0 / 3.0, 1.0 / 3.0),
            pane(2.0 / 3.0, 2.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0),
        ];
        let columns = vec![
            pane(0.0, 0.0, 1.0 / 3.0, 1.0),
            pane(1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0 / 3.0),
            pane(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 1.0 / 3.0),
            pane(1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0 / 3.0),
        ];
        let same = |a: &[Pane], b: &[Pane]| a.iter().zip(b).all(|(got, want)| close(got, want));
        let mirrored = |a: &[Pane]| -> Vec<Pane> {
            a.iter()
                .map(|p| pane(1.0 - p.x - p.w, p.y, p.w, p.h))
                .collect()
        };
        assert!(same(&layout(&[1.0; 4], 0), &bento), "{bento:?}");
        assert!(same(&layout(&[1.0; 4], 1), &mirrored(&bento)));
        assert!(same(&layout(&[1.0; 4], 2), &columns), "{columns:?}");
        assert!(same(&layout(&[1.0; 4], 3), &mirrored(&columns)));
        for seed in 0..4 {
            let panes = layout(&[1.0, 1.0, 1.0, 1.0], seed);
            assert_eq!(panes.len(), 4);
            assert!(panes.iter().all(|p| area(p) > 0.0));
            assert!(
                panes
                    .iter()
                    .all(|p| (p.w - 0.5).abs() > 1e-5 || (p.h - 0.5).abs() > 1e-5),
                "seed {seed} is bento or columns, not a 2x2: {panes:?}"
            );
            assert!(
                !same(&panes, &plain),
                "seed {seed} is not a plain 2x2: {panes:?}"
            );
            assert!(
                (panes.iter().map(area).sum::<f32>() - 1.0).abs() < 1e-5,
                "seed {seed} covers the tile: {panes:?}"
            );
        }
    }

    #[test]
    fn layout_five_covers_the_tile() {
        let base = vec![
            pane(0.0, 0.0, 0.5, 2.0 / 3.0),
            pane(0.5, 0.0, 0.5, 1.0 / 3.0),
            pane(0.5, 1.0 / 3.0, 0.5, 1.0 / 3.0),
            pane(0.0, 2.0 / 3.0, 0.5, 1.0 / 3.0),
            pane(0.5, 2.0 / 3.0, 0.5, 1.0 / 3.0),
        ];
        let panes = layout(&[1.0; 5], 0);
        assert_eq!(panes.len(), base.len());
        for (got, want) in panes.iter().zip(base.iter()) {
            assert!(close(got, want), "seed 0 pane {got:?} is {want:?}");
        }
        let same = |a: &[Pane], b: &[Pane]| a.iter().zip(b).all(|(got, want)| close(got, want));
        let mirrored = |a: &[Pane]| -> Vec<Pane> {
            a.iter()
                .map(|p| pane(1.0 - p.x - p.w, p.y, p.w, p.h))
                .collect()
        };
        let transposed =
            |a: &[Pane]| -> Vec<Pane> { a.iter().map(|p| pane(p.y, p.x, p.h, p.w)).collect() };
        assert!(same(&layout(&[1.0; 5], 1), &mirrored(&base)));
        assert!(same(&layout(&[1.0; 5], 2), &transposed(&base)));
        assert!(same(&layout(&[1.0; 5], 3), &transposed(&mirrored(&base))));
        for seed in 0..8 {
            let panes = layout(&[2.0, 0.5, 1.0, 1.5, 0.75], seed);
            assert_eq!(panes.len(), 5);
            assert!(panes.iter().all(|p| area(p) > 0.0));
            let covered: f32 = panes.iter().map(area).sum();
            assert!(
                (covered - 1.0).abs() < 1e-5,
                "seed {seed} covers the tile: {panes:?}"
            );
        }
    }

    #[test]
    fn panes_never_overlap_and_stay_inside_the_tile() {
        let aspects = [0.5, 2.0, 1.0, 0.75, 1.5];
        for n in 1..=MAX_SAMPLES {
            for seed in 0..8 {
                let panes = layout(&aspects[..n], seed);
                assert_eq!(panes.len(), n);
                for p in &panes {
                    assert!(p.x >= -1e-6 && p.y >= -1e-6, "seed {seed} n {n}: {p:?}");
                    assert!(p.x + p.w <= 1.0 + 1e-6, "seed {seed} n {n}: {p:?}");
                    assert!(p.y + p.h <= 1.0 + 1e-6, "seed {seed} n {n}: {p:?}");
                    assert!(p.w > 0.0 && p.h > 0.0, "seed {seed} n {n}: {p:?}");
                }
                for i in 0..panes.len() {
                    for j in (i + 1)..panes.len() {
                        let a = &panes[i];
                        let b = &panes[j];
                        let overlap_w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                        let overlap_h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                        assert!(
                            overlap_w <= 1e-6 || overlap_h <= 1e-6,
                            "seed {seed} n {n}: {a:?} overlaps {b:?}"
                        );
                    }
                }
                let covered: f32 = panes.iter().map(|p| p.w * p.h).sum();
                assert!(
                    (covered - 1.0).abs() < 1e-5,
                    "seed {seed} n {n} covers the tile: {panes:?}"
                );
            }
        }
    }

    #[test]
    fn cover_scales_then_keeps_the_centre() {
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let mut bytes = Vec::new();
        for _ in 0..2 {
            for _ in 0..2 {
                bytes.extend_from_slice(&red);
            }
            for _ in 0..2 {
                bytes.extend_from_slice(&blue);
            }
        }
        let halves = cover(&(4, 2, bytes), 2, 2);
        assert_eq!((halves.0, halves.1), (2, 2));
        assert_eq!(pixel(&halves, 0, 0), red);
        assert_eq!(pixel(&halves, 1, 0), blue);
        assert_eq!(pixel(&halves, 0, 1), red);
        assert_eq!(pixel(&halves, 1, 1), blue);

        let small = solid(2, 2, red);
        let grown = cover(&small, 4, 2);
        assert_eq!((grown.0, grown.1), (4, 2));
        for y in 0..2 {
            for x in 0..4 {
                assert_eq!(pixel(&grown, x, y), red, "({x}, {y})");
            }
        }
    }

    #[test]
    fn compose_places_each_sample_in_its_pane() {
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        let samples = [
            solid(64, 64, red),
            solid(64, 64, green),
            solid(64, 64, blue),
        ];
        let image = compose(&samples, 0, 96).expect("three samples make a mosaic");
        assert_eq!((image.0, image.1), (96, 96));
        assert_eq!(pixel(&image, 20, 48), red);
        assert_eq!(pixel(&image, 72, 20), green);
        assert_eq!(pixel(&image, 72, 76), blue);
        for y in 0..96 {
            assert_eq!(pixel(&image, 48, y)[3], 0, "the seam at 48, {y}");
        }
    }

    #[test]
    fn compose_without_samples_is_none() {
        assert!(compose(&[], 0, 96).is_none());
        assert!(compose(&[solid(8, 8, [255, 255, 255, 255])], 0, 0).is_none());
    }

    #[test]
    fn nearest_aspect_takes_each_pane() {
        let panes = layout(&[0.5, 3.0, 1.0], 0);
        assert_eq!(panes.len(), 3);
        assert!(close(&panes[0], &pane(0.0, 0.0, 0.5, 1.0)), "{panes:?}");
        assert!(close(&panes[1], &pane(0.5, 0.5, 0.5, 0.5)), "{panes:?}");
        assert!(close(&panes[2], &pane(0.5, 0.0, 0.5, 0.5)), "{panes:?}");
    }
}
