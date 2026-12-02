//! Composites one mascot frame from the scaled sprites into coverage masks: a sitting frame
//! as it is, or a lying frame with the resting branch on the ground behind it.

use super::sprites::{SpriteSet, RESTING_CUT, RESTING_LEFT, RESTING_LOW, SIT_GROUND, SLEEP_GROUND};
use super::state::Frame;
use super::{animation, sprites, Extent};
use crate::raster::{round_isize, signed, unit_to_byte, Mask, Region};

/// The resting branch's cut end, in cells from the cell's left edge: under the front paw of
/// the lying beaver, so the cut is hidden.
const REST_CUT_AT: f32 = 0.22;

/// How far the mascot's drawing reaches around its cell.
#[must_use]
pub fn extent() -> Extent {
    let sit_ground = SIT_GROUND / sprites::BAKED_CELL;
    let resting_reach = (RESTING_CUT - RESTING_LEFT) / sprites::BAKED_CELL;

    Extent {
        ground: sit_ground,
        left: (resting_reach - REST_CUT_AT).max(0.0),
        above: sit_ground.max(animation::letters_top()),
        below: 1.0 - sit_ground,
    }
}

/// Where the mascot cell sits in the canvas, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Left edge of the cell.
    pub cell_left: isize,
    /// The ground line.
    pub ground: isize,
}

/// The composited frame: `art` is what gets inked, `backing` what shows the outline colour
/// underneath (the filled silhouette, so the art's interior lines read as dark lines).
#[derive(Debug)]
pub struct Canvas {
    pub art: Mask,
    pub backing: Mask,
}

impl Canvas {
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            art: Mask::new(width, height),
            backing: Mask::new(width, height),
        }
    }
}

/// Draws `frame` into `canvas`, replacing what was there. Allocates nothing.
pub fn compose(frame: &Frame, sprites: &SpriteSet, at: Placement, canvas: &mut Canvas) {
    let (art, silhouette) = sprites.of(frame.pose);

    let ground = if frame.pose.is_sitting() {
        SIT_GROUND
    } else {
        SLEEP_GROUND
    };

    let origin = (
        at.cell_left,
        at.ground - round_isize(ground * sprites.factor),
    );
    canvas.art.place(art, origin);
    canvas.backing.place(silhouette, origin);

    if !frame.pose.is_sitting() {
        lay_branch(sprites, at, canvas);
    }
}

/// Draws the resting branch on the ground behind the lying figure already in the canvas,
/// its cut end hidden under the front paw.
fn lay_branch(sprites: &SpriteSet, at: Placement, canvas: &mut Canvas) {
    let cell = sprites::BAKED_CELL * sprites.factor;
    let cut = coord_f32(at.cell_left) + REST_CUT_AT * cell;
    let branch_left = round_isize(cut - RESTING_CUT * sprites.factor);
    let branch_top = at.ground - round_isize(RESTING_LOW * sprites.factor);
    let resting = &sprites.resting;

    // Only the branch's own rectangle changes; elsewhere the canvas is the figure.
    let index = |v: isize| usize::try_from(v.max(0)).unwrap_or(0);

    let bounds = Region {
        left: index(branch_left),
        top: index(branch_top),
        right: index(branch_left + signed(resting.width())),
        bottom: index(branch_top + signed(resting.height())),
    }
    .clip(canvas.art.width(), canvas.art.height());

    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            let branch = resting.get(signed(x) - branch_left, signed(y) - branch_top);

            if branch == 0 {
                continue;
            }

            // Behind the beaver: only where its filled silhouette leaves room.
            let index = y * canvas.art.width() + x;
            let beaver = f32::from(canvas.art.pixels()[index]) / 255.0;
            let body = f32::from(canvas.backing.pixels()[index]) / 255.0;
            let behind = f32::from(branch) / 255.0 * (1.0 - body);

            canvas.art.pixels_mut()[index] = unit_to_byte(beaver + behind * (1.0 - beaver));
        }
    }
}

/// A signed pixel coordinate as `f32`.
#[expect(
    clippy::cast_precision_loss,
    reason = "canvas coordinates are a few thousand pixels at most, exact in f32"
)]
fn coord_f32(v: isize) -> f32 {
    v as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mascot::state::{Mouth, Pose, Stage};

    const CELL: f32 = 80.0;

    const AT: Placement = Placement {
        cell_left: 40,
        ground: 100,
    };

    fn render(pose: Pose) -> Canvas {
        let sprites = SpriteSet::new(CELL);
        let mut canvas = Canvas::new(140, 120);
        let frame = Frame {
            pose,
            letters: None,
        };

        compose(&frame, &sprites, AT, &mut canvas);

        canvas
    }

    fn eating(stage: u8, mouth: Mouth) -> Result<Canvas, String> {
        let stage = Stage::new(stage).ok_or(format!("no stage {stage}"))?;

        Ok(render(Pose::Eating(stage, mouth)))
    }

    /// Top of the sitting cell in the canvas.
    fn cell_top() -> isize {
        AT.ground - round_isize(SIT_GROUND / sprites::BAKED_CELL * CELL)
    }

    /// Total coverage in a rectangle given in cell fractions, x from the cell's left edge
    /// and y from the top of the sitting cell.
    fn coverage_in(canvas: &Canvas, xs: (f32, f32), ys: (f32, f32)) -> u32 {
        let range = |(from, to): (f32, f32)| round_isize(from * CELL)..round_isize(to * CELL);

        range(ys)
            .flat_map(|y| range(xs).map(move |x| (x, y)))
            .map(|(x, y)| u32::from(canvas.art.get(x + AT.cell_left, y + cell_top())))
            .sum()
    }

    /// Leftmost solid column of the lower half of the sitting cell, from the cell's left.
    fn leftmost_below_the_chest(canvas: &Canvas) -> Option<isize> {
        let rows = cell_top() + 40..cell_top() + 70;

        (0..140)
            .find(|&x| rows.clone().any(|y| canvas.art.get(x, y) > 128))
            .map(|x| x - AT.cell_left)
    }

    #[test]
    fn extent_reserves_room_for_the_resting_branch_and_letters() {
        let extent = extent();

        assert!(
            extent.left > 0.3 && extent.left < 0.4,
            "resting branch: {}",
            extent.left
        );

        assert!(extent.above > 0.92, "head and letters: {}", extent.above);
        assert!(extent.below > 0.0 && extent.below < 0.1);
        assert!((extent.ground + extent.below - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_branch_gets_shorter_from_its_far_end_stage_by_stage() -> Result<(), String> {
        let reach = |stage| eating(stage, Mouth::Closed).map(|c| leftmost_below_the_chest(&c));
        // From stage 3 on the branch ends in front of the body, so the hip is leftmost.
        let (whole, shorter, stub) = (reach(1)?, reach(2)?, reach(5)?);

        assert!(
            whole < shorter && shorter < stub,
            "{whole:?} {shorter:?} {stub:?}"
        );

        assert!(
            whole.is_some_and(|x| x < 8),
            "a whole branch reaches the cell's edge"
        );

        Ok(())
    }

    #[test]
    fn open_and_closed_frames_differ_only_around_the_mouth() -> Result<(), String> {
        for stage in 1..=5 {
            let closed = eating(stage, Mouth::Closed)?;
            let open = eating(stage, Mouth::Open)?;

            let changed: Vec<(isize, isize)> = (0..120)
                .flat_map(|y| (0..140).map(move |x| (x, y)))
                .filter(|&(x, y)| closed.art.get(x, y).abs_diff(open.art.get(x, y)) > 64)
                .map(|(x, y)| (x - AT.cell_left, y - cell_top()))
                .collect();

            assert!(!changed.is_empty(), "stage {stage}: the mouth opens");

            // Below the eyes and above the belly, in the middle of the cell.
            let mouth = |&(x, y): &(isize, isize)| (24..56).contains(&x) && (14..44).contains(&y);
            let elsewhere: Vec<_> = changed.iter().filter(|p| !mouth(p)).collect();

            assert!(elsewhere.is_empty(), "stage {stage}: {elsewhere:?}");
        }

        Ok(())
    }

    #[test]
    fn sleeping_puts_the_resting_branch_left_of_the_cell() {
        let canvas = render(Pose::Asleep);
        let ground = SIT_GROUND / sprites::BAKED_CELL;

        assert!(coverage_in(&canvas, (-0.3, -0.1), (ground - 0.12, ground)) > 0);
        assert_eq!(
            coverage_in(&canvas, (-0.5, 1.2), (ground + 0.03, 1.2)),
            0,
            "nothing below the ground"
        );
    }

    #[test]
    fn no_branch_lies_on_the_ground_while_sitting() {
        let canvas = render(Pose::Gulp);

        assert_eq!(coverage_in(&canvas, (-0.5, 0.0), (0.0, 1.0)), 0);
    }

    #[test]
    fn backing_is_the_filled_silhouette() -> Result<(), String> {
        let canvas = eating(1, Mouth::Open)?;
        let art: u32 = canvas.art.pixels().iter().map(|&a| u32::from(a)).sum();
        let backing: u32 = canvas.backing.pixels().iter().map(|&b| u32::from(b)).sum();

        assert!(backing > art, "holes in the art are backed");

        Ok(())
    }
}
