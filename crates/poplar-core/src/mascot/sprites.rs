use super::state::{Mouth, Pose, Stage};
use crate::raster::{dim_f32, resample, round_isize, Mask};

include!(concat!(env!("OUT_DIR"), "/sprites.rs"));

#[derive(Debug, Clone, Copy)]
pub(crate) struct Baked {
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

    fn scaled(self, factor: f32) -> Mask {
        let width = scaled_len(self.width, factor);
        let height = scaled_len(self.height, factor);

        resample(self.alpha, self.width, (0.0, 0.0), factor, width, height)
    }

    pub(crate) fn cropped(self, origin: (f32, f32), factor: f32, side: usize) -> Mask {
        resample(self.alpha, self.width, origin, factor, side, side)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BakedColumn {
    closed: Baked,
    open: Baked,
    silhouette: Baked,
}

pub(crate) fn baked(pose: Pose) -> (Baked, Baked) {
    match pose {
        Pose::Eating(stage, mouth) => {
            let column = EATING[stage.index()];

            let art = match mouth {
                Mouth::Closed => column.closed,
                Mouth::Open => column.open,
            };

            (art, column.silhouette)
        }
        Pose::Gulp => (GULP, GULP_SILHOUETTE),
        Pose::Reach => (REACH, REACH_SILHOUETTE),
        Pose::Lift => (LIFT, LIFT_SILHOUETTE),
        Pose::Drowsy => (DROWSY, DROWSY_SILHOUETTE),
        Pose::Lying => (SETTLING, SETTLING_SILHOUETTE),
        Pose::Asleep => (ASLEEP, ASLEEP_SILHOUETTE),
        Pose::AsleepInhale => (ASLEEP_INHALE, ASLEEP_INHALE_SILHOUETTE),
    }
}

fn scaled_len(len: usize, factor: f32) -> usize {
    usize::try_from(round_isize((dim_f32(len) * factor).ceil())).unwrap_or(0)
}

#[derive(Debug)]
pub(crate) struct Figure {
    pub(crate) art: Mask,
    pub(crate) silhouette: Mask,
}

impl Figure {
    fn scaled(pose: Pose, factor: f32) -> Self {
        let (art, silhouette) = baked(pose);

        Self {
            art: art.scaled(factor),
            silhouette: silhouette.scaled(factor),
        }
    }
}

#[derive(Debug)]
struct Column {
    closed: Mask,
    open: Mask,
    silhouette: Mask,
}

#[derive(Debug)]
pub struct SpriteSet {
    pub(crate) factor: f32,
    eating: [Column; Stage::COUNT],
    gulp: Figure,
    reach: Figure,
    lift: Figure,
    drowsy: Figure,
    lying: Figure,
    asleep: Figure,
    asleep_inhale: Figure,
    pub(crate) resting: Mask,
}

impl SpriteSet {
    #[must_use]
    pub fn new(cell_px: f32) -> Self {
        let factor = cell_px / BAKED_CELL;
        let figure = |pose: Pose| Figure::scaled(pose, factor);

        Self {
            factor,
            eating: EATING.map(|column| Column {
                closed: column.closed.scaled(factor),
                open: column.open.scaled(factor),
                silhouette: column.silhouette.scaled(factor),
            }),
            gulp: figure(Pose::Gulp),
            reach: figure(Pose::Reach),
            lift: figure(Pose::Lift),
            drowsy: figure(Pose::Drowsy),
            lying: figure(Pose::Lying),
            asleep: figure(Pose::Asleep),
            asleep_inhale: figure(Pose::AsleepInhale),
            resting: RESTING.scaled(factor),
        }
    }

    pub(crate) fn of(&self, pose: Pose) -> (&Mask, &Mask) {
        let figure = match pose {
            Pose::Eating(stage, mouth) => {
                let column = &self.eating[stage.index()];

                let art = match mouth {
                    Mouth::Closed => &column.closed,
                    Mouth::Open => &column.open,
                };

                return (art, &column.silhouette);
            }
            Pose::Gulp => &self.gulp,
            Pose::Reach => &self.reach,
            Pose::Lift => &self.lift,
            Pose::Drowsy => &self.drowsy,
            Pose::Lying => &self.lying,
            Pose::Asleep => &self.asleep,
            Pose::AsleepInhale => &self.asleep_inhale,
        };

        (&figure.art, &figure.silhouette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_scale_to_the_cell_size() {
        let sprites = SpriteSet::new(80.0);

        for pose in Pose::ALL {
            let (art, silhouette) = sprites.of(pose);

            assert_eq!(art.width(), 80, "{pose:?}");
            assert_eq!(silhouette.width(), 80, "{pose:?}");
        }
    }

    #[test]
    fn every_silhouette_covers_its_art_and_fills_its_holes() {
        let sprites = SpriteSet::new(240.0);

        for pose in Pose::ALL {
            let (art, silhouette) = sprites.of(pose);
            let (art, silhouette) = (art.pixels(), silhouette.pixels());

            assert!(
                art.iter().zip(silhouette).all(|(a, s)| s >= a),
                "{pose:?} pokes out of its silhouette"
            );

            let holes = art
                .iter()
                .zip(silhouette)
                .filter(|&(&a, &s)| a < 64 && s > 192)
                .count();

            assert!(holes > 200, "{pose:?}: eyes and outlines filled: {holes}");
        }
    }
}
