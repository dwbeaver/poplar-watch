//! The mascot's sprites.
//!
//! `build.rs` bakes them into the executable as 8-bit alpha for a cell of `BAKED_CELL`
//! pixels (an 80 DIP cell at 3x); `SpriteSet` holds them scaled for the current cell size,
//! which is all the widget keeps in memory.

use crate::raster::{dim_f32, floor_isize, resample, round_isize, Mask};

include!(concat!(env!("OUT_DIR"), "/sprites.rs"));

/// An alpha mask baked into the executable.
#[derive(Debug, Clone, Copy)]
pub struct Baked {
    width: usize,
    height: usize,
    alpha: &'static [u8],
}

impl Baked {
    const fn new(width: usize, height: usize, alpha: &'static [u8]) -> Self {
        Self {
            width,
            height,
            alpha,
        }
    }

    /// The mask at `factor` times its baked size.
    fn scaled(self, factor: f32) -> Mask {
        let width = scaled_len(self.width, factor);
        let height = scaled_len(self.height, factor);

        resample(self.alpha, self.width, (0.0, 0.0), factor, width, height)
    }
}

fn scaled_len(len: usize, factor: f32) -> usize {
    usize::try_from(round_isize((dim_f32(len) * factor).ceil())).unwrap_or(0)
}

/// A pose of the beaver and its silhouette with every interior hole filled.
#[derive(Debug)]
pub(crate) struct Figure {
    pub art: Mask,
    pub(crate) silhouette: Mask,
}

/// The held branch: its art, the stem alone, the stem grown by the gap knocked out around it
/// on the body, and the stem's centre line.
#[derive(Debug)]
pub(crate) struct HeldBranch {
    pub art: Mask,
    pub(crate) stem: Mask,
    pub(crate) stem_gap: Mask,
    /// Centre row of the stem per baked column, in scaled pixels.
    centre: Vec<f32>,
    factor: f32,
}

impl HeldBranch {
    /// Row of the stem's centre at column `x`, both in scaled pixels.
    pub(crate) fn centre_at(&self, x: f32) -> f32 {
        let column = x / self.factor - 0.5;
        let left = floor_isize(column);
        let blend = column - column.floor();

        let at = |index: isize| {
            let last = self.centre.len().saturating_sub(1);
            let index = usize::try_from(index).unwrap_or(0).min(last);
            self.centre.get(index).copied().unwrap_or(0.0)
        };

        at(left) + (at(left + 1) - at(left)) * blend
    }
}

/// Every sprite at one cell size.
#[derive(Debug)]
pub struct SpriteSet {
    /// Scaled pixels per baked pixel.
    pub factor: f32,
    pub(crate) mouth_closed: Figure,
    pub(crate) mouth_open: Figure,
    pub(crate) drowsy: Figure,
    pub(crate) lying: Figure,
    pub(crate) asleep: Figure,
    pub(crate) asleep_inhale: Figure,
    pub(crate) held: HeldBranch,
    pub(crate) resting: Mask,
}

impl SpriteSet {
    /// Scales every sprite for a cell `cell_px` pixels wide.
    #[must_use]
    pub fn new(cell_px: f32) -> Self {
        let factor = cell_px / BAKED_CELL;
        let sitting_silhouette = SIT_SILHOUETTE.scaled(factor);

        let figure = |art: Baked, silhouette: &Mask| Figure {
            art: art.scaled(factor),
            silhouette: silhouette.clone(),
        };

        let lying = |art: Baked, silhouette: Baked| Figure {
            art: art.scaled(factor),
            silhouette: silhouette.scaled(factor),
        };

        let (rows, rest) = STEM_CENTRE.as_chunks::<4>();
        debug_assert!(rest.is_empty(), "build.rs writes whole f32 rows");

        let centre = rows
            .iter()
            .map(|&bytes| f32::from_le_bytes(bytes) * factor)
            .collect();

        Self {
            factor,
            mouth_closed: figure(SIT_CLOSED, &sitting_silhouette),
            mouth_open: figure(SIT_OPEN, &sitting_silhouette),
            drowsy: figure(DROWSY, &sitting_silhouette),
            lying: lying(SETTLING, SETTLING_SILHOUETTE),
            asleep: lying(ASLEEP, ASLEEP_SILHOUETTE),
            asleep_inhale: lying(ASLEEP_INHALE, ASLEEP_INHALE_SILHOUETTE),
            held: HeldBranch {
                art: BRANCH.scaled(factor),
                stem: STEM.scaled(factor),
                stem_gap: STEM_GAP.scaled(factor),
                centre,
                factor,
            },
            resting: RESTING.scaled(factor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_scale_to_the_cell_size() {
        let sprites = SpriteSet::new(80.0);

        assert_eq!(sprites.mouth_closed.art.width(), 80);
        assert_eq!(sprites.mouth_closed.silhouette.height(), 80);
        assert_eq!(sprites.asleep.art.width(), 80);
    }

    #[test]
    fn silhouette_covers_the_art_and_fills_its_holes() {
        let sprites = SpriteSet::new(240.0);
        let figure = &sprites.mouth_closed;
        let art = figure.art.pixels();
        let silhouette = figure.silhouette.pixels();

        assert!(art.iter().zip(silhouette).all(|(a, s)| s >= a));

        let holes = art
            .iter()
            .zip(silhouette)
            .filter(|&(&a, &s)| a < 64 && s > 192)
            .count();
        assert!(
            holes > 200,
            "eyes, nose and outlines are filled: {holes} pixels"
        );
    }

    #[test]
    fn stem_centre_lies_on_the_stem() {
        let sprites = SpriteSet::new(240.0);
        let held = &sprites.held;

        // Bark marks are small holes in the stem, so look a pixel either side of the line.
        for x in (2..held.art.width() * 3 / 4).step_by(3) {
            let x = dim_f32(x) + 0.5;
            let y = held.centre_at(x);
            let on_stem = [-1.5, 0.0, 1.5]
                .into_iter()
                .any(|dy| held.stem.sample(x, y + dy) > 0.5);
            assert!(on_stem, "stem at column {x}, row {y}");
        }
    }
}
