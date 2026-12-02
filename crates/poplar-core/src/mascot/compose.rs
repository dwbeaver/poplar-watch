//! Composites one mascot frame from the scaled sprites into coverage masks.
//!
//! Coordinates in the constants are fractions of the sitting cell, x right and y down.

use super::sprites::{
    Figure, SpriteSet, RESTING_CUT, RESTING_LEFT, RESTING_LOW, SIT_GROUND, SLEEP_GROUND,
};
use super::state::{Frame, Pose};
use super::{animation, sprites, Extent};
use crate::raster::{dim_f32, floor_isize, round_isize, signed, unit_to_byte, Mask, Region};

/// The bitten end of the held branch: inside the mouth, below the upper lip.
const MOUTH: (f32, f32) = (0.468, 0.432);

/// The paw holding the branch, as an ellipse (centre, radii). The beaver's own pixels are
/// drawn over the branch only in a band across it where the fingers are (`FINGERS`), so the
/// stem stays continuous through the palm and is gripped rather than cut in two.
///
/// The paw is drawn in the art on the line the branch follows: `BRANCH_DEGREES` down from
/// `MOUTH`. Changing that angle means moving the paw in the three sitting frames as well.
const FIST: ((f32, f32), (f32, f32)) = ((0.300, 0.631), (0.074, 0.068));

/// Width of the finger band, measured along the branch: the two finger lines in the art and
/// a little margin (50 of 1254 source pixels). It runs across the branch, centred on the fist,
/// and is clipped to the fist ellipse.
const FINGERS: f32 = 0.040;

/// The teeth biting the branch's end, as an ellipse (centre, radii). The beaver is drawn over
/// the branch inside it.
const TEETH: ((f32, f32), (f32, f32)) = ((0.470, 0.398), (0.050, 0.036));

/// The head, as x and y ranges. No part of the held branch is ever drawn inside it.
const HEAD_X: (f32, f32) = (0.10, 0.85);
const HEAD_Y: (f32, f32) = (0.00, 0.388);

/// The held branch runs from the mouth down and to the left at this angle below horizontal.
const BRANCH_DEGREES: f32 = 50.0;

/// The resting branch's cut end, from the cell's left edge. It ends under the front paw.
const REST_CUT_AT: f32 = 0.22;

/// How far the mascot's drawing reaches around its cell.
#[must_use]
pub fn extent() -> Extent {
    let sit_ground = SIT_GROUND / sprites::BAKED_CELL;
    let resting_reach = (RESTING_CUT - RESTING_LEFT) / sprites::BAKED_CELL;

    Extent {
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
    let figure = match frame.pose {
        Pose::MouthClosed => &sprites.mouth_closed,
        Pose::MouthOpen => &sprites.mouth_open,
        Pose::Drowsy => &sprites.drowsy,
        Pose::Lying => &sprites.lying,
        Pose::Asleep => &sprites.asleep,
        Pose::AsleepInhale => &sprites.asleep_inhale,
    };

    if frame.pose.is_sitting() {
        let top = at.ground - round_isize(SIT_GROUND * sprites.factor);
        blit(figure, (at.cell_left, top), canvas);
        hold_branch(sprites, figure, (at.cell_left, top), frame.eaten, canvas);
    } else {
        let top = at.ground - round_isize(SLEEP_GROUND * sprites.factor);
        lie_beside_branch(sprites, figure, (at.cell_left, top), at, canvas);
    }
}

/// Copies the figure's art and silhouette into the canvas with its top-left at `origin`.
fn blit(figure: &Figure, origin: (isize, isize), canvas: &mut Canvas) {
    canvas.art.place(&figure.art, origin);
    canvas.backing.place(&figure.silhouette, origin);
}

/// Layers the held branch around the sitting figure already in the canvas:
///
/// 1. the whole branch, outside the head and outside the filled silhouette, so leaves show
///    only beside the body;
/// 2. the beaver (already drawn);
/// 3. on the body, a gap knocked out around the stem and the stem drawn into it, so the stem
///    reads where it crosses the body;
/// 4. the beaver's own pixels restored inside the paw and teeth.
fn hold_branch(
    sprites: &SpriteSet,
    figure: &Figure,
    (left, top): (isize, isize),
    eaten: f32,
    canvas: &mut Canvas,
) {
    let cell = sprites::BAKED_CELL * sprites.factor;
    let held = &sprites.held;
    let origin = (coord_f32(left), coord_f32(top));
    let bitten = eaten.clamp(0.0, 1.0) * sprites::BRANCH_LENGTH * sprites.factor;
    let pose = BranchPose::new(origin, cell, (bitten, held.centre_at(bitten)));

    let span = (dim_f32(held.art.width()), dim_f32(held.art.height()));

    let corners = [
        (bitten, 0.0),
        (span.0, 0.0),
        (bitten, span.1),
        (span.0, span.1),
    ];

    let bounds = bounds_around(
        &corners.map(|corner| pose.to_canvas(corner)),
        canvas.art.width(),
        canvas.art.height(),
    );

    let head_x = (origin.0 + HEAD_X.0 * cell)..(origin.0 + HEAD_X.1 * cell);
    let head_y = (origin.1 + HEAD_Y.0 * cell)..(origin.1 + HEAD_Y.1 * cell);
    let fingers = FingerBand::new(&pose, origin, cell);
    let teeth = Ellipse::in_cell(TEETH, origin, cell);

    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            let point = (dim_f32(x) + 0.5, dim_f32(y) + 0.5);

            if head_x.contains(&point.0) && head_y.contains(&point.1) {
                continue;
            }

            let (u, v) = pose.to_branch(point);
            // Soft one-pixel edge where the branch has been bitten off.
            let kept = (u - bitten + 0.5).clamp(0.0, 1.0);

            if kept <= 0.0 {
                continue;
            }

            let (fx, fy) = (signed(x) - left, signed(y) - top);

            let pixel = HeldPixel {
                branch: held.art.sample(u, v) * kept,
                stem: held.stem.sample(u, v) * kept,
                gap: held.stem_gap.sample(u, v) * kept,
                beaver: f32::from(figure.art.get(fx, fy)) / 255.0,
                body: f32::from(figure.silhouette.get(fx, fy)) / 255.0,
                grip: fingers.weight(point).max(teeth.weight(point)),
            };

            canvas.art.set(x, y, unit_to_byte(pixel.blend()));
        }
    }
}

/// Where the held branch lies: its bitten end at the mouth, running down and to the left.
struct BranchPose {
    mouth: (f32, f32),
    /// The point of the branch image that sits at the mouth: the stem centre where bitten.
    anchor: (f32, f32),
    sin: f32,
    cos: f32,
}

impl BranchPose {
    fn new(origin: (f32, f32), cell: f32, anchor: (f32, f32)) -> Self {
        // Branch x runs from the mouth towards the leafy tip.
        let (sin, cos) = (180.0 - BRANCH_DEGREES).to_radians().sin_cos();

        Self {
            mouth: (origin.0 + MOUTH.0 * cell, origin.1 + MOUTH.1 * cell),
            anchor,
            sin,
            cos,
        }
    }

    fn to_canvas(&self, (u, v): (f32, f32)) -> (f32, f32) {
        let (du, dv) = (u - self.anchor.0, v - self.anchor.1);

        (
            self.mouth.0 + du * self.cos - dv * self.sin,
            self.mouth.1 + du * self.sin + dv * self.cos,
        )
    }

    fn to_branch(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (dx, dy) = (x - self.mouth.0, y - self.mouth.1);

        (
            self.anchor.0 + dx * self.cos + dy * self.sin,
            self.anchor.1 - dx * self.sin + dy * self.cos,
        )
    }
}

/// Everything that meets at one pixel of the eating frame, as coverage in 0.0..=1.0.
struct HeldPixel {
    branch: f32,
    stem: f32,
    gap: f32,
    beaver: f32,
    /// The filled silhouette.
    body: f32,
    /// Under the fingers or the teeth.
    grip: f32,
}

impl HeldPixel {
    /// The layers listed on `hold_branch`, back to front.
    fn blend(&self) -> f32 {
        let behind = self.branch * (1.0 - self.body);
        let with_beaver = self.beaver + behind * (1.0 - self.beaver);
        let knocked_out = with_beaver * (1.0 - self.gap * self.body);
        let stem_on_body = self.stem * self.body;
        let with_stem = stem_on_body + knocked_out * (1.0 - stem_on_body);

        with_stem * (1.0 - self.grip) + self.beaver * self.grip
    }
}

/// Draws the lying figure with the resting branch on the ground behind it, its cut end
/// hidden under the front paw.
fn lie_beside_branch(
    sprites: &SpriteSet,
    figure: &Figure,
    (left, top): (isize, isize),
    at: Placement,
    canvas: &mut Canvas,
) {
    let cell = sprites::BAKED_CELL * sprites.factor;
    let cut = coord_f32(left) + REST_CUT_AT * cell;
    let branch_left = round_isize(cut - RESTING_CUT * sprites.factor);
    let branch_top = at.ground - round_isize(RESTING_LOW * sprites.factor);
    let resting = &sprites.resting;

    blit(figure, (left, top), canvas);

    // Only the branch's own rectangle changes; elsewhere the canvas is the figure.
    let corners = [
        (coord_f32(branch_left), coord_f32(branch_top)),
        (
            coord_f32(branch_left) + dim_f32(resting.width()),
            coord_f32(branch_top) + dim_f32(resting.height()),
        ),
    ];

    let bounds = bounds_around(&corners, canvas.art.width(), canvas.art.height());

    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            let branch = resting.get(signed(x) - branch_left, signed(y) - branch_top);

            if branch == 0 {
                continue;
            }

            let index = y * canvas.art.width() + x;
            let beaver = f32::from(canvas.art.pixels()[index]) / 255.0;
            let body = f32::from(canvas.backing.pixels()[index]) / 255.0;
            let behind = f32::from(branch) / 255.0 * (1.0 - body);

            canvas.art.pixels_mut()[index] = unit_to_byte(beaver + behind * (1.0 - beaver));
        }
    }
}

/// The fingers closed around the branch: a band across the branch through the fist centre,
/// `FINGERS` wide along the branch, clipped to the fist.
struct FingerBand {
    fist: Ellipse,
    /// Unit vector along the branch, from the pose, so band and branch cannot disagree.
    along: (f32, f32),
    half_width: f32,
}

impl FingerBand {
    fn new(pose: &BranchPose, origin: (f32, f32), cell: f32) -> Self {
        Self {
            fist: Ellipse::in_cell(FIST, origin, cell),
            along: (pose.cos, pose.sin),
            half_width: FINGERS * cell / 2.0,
        }
    }

    /// 1.0 under the fingers, 0.0 elsewhere, with edges that fade over about one pixel.
    fn weight(&self, (x, y): (f32, f32)) -> f32 {
        let (dx, dy) = (x - self.fist.centre.0, y - self.fist.centre.1);
        let distance_along = (dx * self.along.0 + dy * self.along.1).abs();
        let in_band = (self.half_width - distance_along + 0.5).clamp(0.0, 1.0);

        in_band.min(self.fist.weight((x, y)))
    }
}

/// An ellipse in canvas pixels whose edge fades over about one pixel.
struct Ellipse {
    centre: (f32, f32),
    radii: (f32, f32),
}

impl Ellipse {
    fn in_cell(
        ((cx, cy), (rx, ry)): ((f32, f32), (f32, f32)),
        origin: (f32, f32),
        cell: f32,
    ) -> Self {
        Self {
            centre: (origin.0 + cx * cell, origin.1 + cy * cell),
            radii: (rx * cell, ry * cell),
        }
    }

    /// 1.0 inside, 0.0 outside.
    fn weight(&self, (x, y): (f32, f32)) -> f32 {
        let dx = (x - self.centre.0) / self.radii.0;
        let dy = (y - self.centre.1) / self.radii.1;
        let distance = dx.hypot(dy);

        ((1.0 - distance) * self.radii.0.min(self.radii.1) + 0.5).clamp(0.0, 1.0)
    }
}

/// The pixels covering some points, with a pixel to spare for antialiasing, clipped to a
/// `width` x `height` canvas.
fn bounds_around(points: &[(f32, f32)], width: usize, height: usize) -> Region {
    let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
    let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);

    for &(x, y) in points {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    let index = |v: f32| usize::try_from(floor_isize(v)).unwrap_or(0);

    Region {
        left: index(min_x - 1.0),
        top: index(min_y - 1.0),
        right: index(max_x + 2.0),
        bottom: index(max_y + 2.0),
    }
    .clip(width, height)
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
    use crate::mascot::state::{Mascot, Phase};
    use crate::metrics::Percent;
    use std::time::Duration;

    const CELL: f32 = 80.0;

    fn render(phase: Phase, eaten: f32) -> (Canvas, Placement) {
        let sprites = SpriteSet::new(CELL);

        let at = Placement {
            cell_left: 40,
            ground: 100,
        };

        let mut canvas = Canvas::new(140, 120);
        let frame = Mascot::posed(phase, Percent::new(30.0), eaten).frame(Duration::ZERO);

        compose(&frame, &sprites, at, &mut canvas);

        (canvas, at)
    }

    fn coverage_in(canvas: &Canvas, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> u32 {
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .map(|(x, y)| u32::from(canvas.art.get(signed(x), signed(y))))
            .sum()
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
    }

    /// Pixels in a rectangle of the cell (in cell fractions) that differ from the plain
    /// sitting beaver.
    fn changed_in(canvas: &Canvas, at: Placement, xs: (f32, f32), ys: (f32, f32)) -> usize {
        let sprites = SpriteSet::new(CELL);
        let top = at.ground - round_isize(SIT_GROUND * sprites.factor);
        let figure = &sprites.mouth_closed;
        let range = |(from, to): (f32, f32)| round_isize(from * CELL)..round_isize(to * CELL);

        range(ys)
            .flat_map(|y| range(xs).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.art.get(x + at.cell_left, y + top) != figure.art.get(x, y))
            .count()
    }

    #[test]
    fn eating_shortens_the_branch_from_the_tip_side() {
        let (whole, at) = render(Phase::Eating, 0.0);
        let (stub, _) = render(Phase::Eating, 0.47);
        // Near the leafy tip, down and left of the mouth, and near the bitten end.
        let tip = ((0.08, 0.24), (0.72, 0.95));
        let bitten_end = ((0.38, 0.47), (0.43, 0.52));

        assert!(
            changed_in(&whole, at, tip.0, tip.1) > 20,
            "a whole branch reaches the tip area"
        );

        assert_eq!(
            changed_in(&stub, at, tip.0, tip.1),
            0,
            "a short one does not"
        );

        assert!(
            changed_in(&stub, at, bitten_end.0, bitten_end.1) > 0,
            "both reach the mouth"
        );
    }

    #[test]
    fn the_stem_shows_in_the_palm_and_only_the_fingers_cover_it() {
        let sprites = SpriteSet::new(CELL * 3.0);

        let at = Placement {
            cell_left: 120,
            ground: 300,
        };

        let mut canvas = Canvas::new(420, 360);
        let frame = Mascot::posed(Phase::Eating, Percent::new(30.0), 0.0).frame(Duration::ZERO);
        compose(&frame, &sprites, at, &mut canvas);

        let cell = CELL * 3.0;
        let top = at.ground - round_isize(SIT_GROUND * sprites.factor);
        let (sin, cos) = (180.0 - BRANCH_DEGREES).to_radians().sin_cos();
        let figure = &sprites.mouth_closed;

        // Pixels of the stem's lane, a given distance along the branch from the fist centre,
        // that differ from the plain beaver.
        let changed_at = |along: f32| {
            (-4..=4)
                .filter(|&across| {
                    let across = coord_f32(across);
                    let x = FIST.0 .0 * cell + along * cos - across * sin;
                    let y = FIST.0 .1 * cell + along * sin + across * cos;
                    let (x, y) = (round_isize(x), round_isize(y));

                    canvas.art.get(x + at.cell_left, y + top) != figure.art.get(x, y)
                })
                .count()
        };

        assert_eq!(
            changed_at(0.0),
            0,
            "under the fingers the paw is the beaver's own"
        );

        assert!(
            changed_at(0.05 * cell) > 0,
            "the stem crosses the palm towards the mouth"
        );

        assert!(changed_at(-0.05 * cell) > 0, "and away from it");
    }

    #[test]
    fn the_branch_never_enters_the_head() {
        let sprites = SpriteSet::new(CELL);
        let (canvas, at) = render(Phase::Eating, 0.0);
        let top = at.ground - round_isize(SIT_GROUND * sprites.factor);
        let figure = &sprites.mouth_closed;

        for y in 0..usize::try_from(round_isize(HEAD_Y.1 * CELL) - 1).unwrap_or(0) {
            for x in 9..67 {
                let canvas_x = signed(x) + at.cell_left;
                let canvas_y = signed(y) + top;
                assert_eq!(
                    canvas.art.get(canvas_x, canvas_y),
                    figure.art.get(signed(x), signed(y)),
                    "head pixel {x},{y} is the beaver's own"
                );
            }
        }
    }

    #[test]
    fn sleeping_puts_the_resting_branch_left_of_the_cell() {
        let (canvas, at) = render(Phase::Sleeping, 0.0);
        let left_of_cell = usize::try_from(at.cell_left).unwrap_or(0);
        let ground = usize::try_from(at.ground).unwrap_or(0);

        assert!(coverage_in(&canvas, 15..left_of_cell, ground - 10..ground) > 0);
        assert_eq!(
            coverage_in(&canvas, 0..140, ground + 2..120),
            0,
            "nothing below the ground"
        );
    }

    #[test]
    fn backing_is_the_filled_silhouette() {
        let (canvas, _) = render(Phase::Eating, 0.0);
        let art: u32 = canvas.art.pixels().iter().map(|&a| u32::from(a)).sum();
        let backing: u32 = canvas.backing.pixels().iter().map(|&b| u32::from(b)).sum();

        assert!(backing > art, "holes in the art are backed");
    }
}
