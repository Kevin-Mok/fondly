//! Pure zoom and pan math. Card S3.
use crate::types::Want;

pub const MIN_CELL: f32 = 96.0;
pub const DEFAULT_CELL: f32 = 200.0;

/// One zoom step: x1.2 or /1.2, clamped to `MIN_CELL..=max`.
pub fn step(_cell: f32, _up: bool, _max: f32) -> f32 {
    todo!("S3")
}

/// Smallest tier >= `cell * scale`, else `Px` rounded up to a multiple of 256.
pub fn want_for(_cell: f32, _scale: f32) -> Want {
    todo!("S3")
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
pub fn zoom_at(_v: View, _factor: f32, _pointer: [f32; 2], _win: [f32; 2], _img: [f32; 2]) -> View {
    todo!("S3")
}

/// One image pixel per device pixel.
pub fn actual_size(_v: View, _win: [f32; 2], _img: [f32; 2], _scale: f32) -> View {
    todo!("S3")
}
