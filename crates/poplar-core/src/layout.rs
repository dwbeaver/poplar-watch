//! Where everything goes: the widget's size and regions at a given scale, and where on
//! screen it sits.
//!
//! The mascot cell is on the left and the HUD block on the right, with the cell centred
//! vertically against the block.

use crate::config::Anchor;
use crate::mascot::{Extent, CELL_DIP};
use crate::raster::{round_isize, Region};

/// Clear border around everything drawn, in DIPs: room for the outline and antialiasing.
const PAD: f32 = 4.0;

/// Space between the mascot cell and the HUD block, in DIPs.
const GAP: f32 = 4.0;

/// A screen rectangle in physical pixels; `right` and `bottom` are exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The widget's geometry at one scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Pixels per DIP.
    pub scale: f32,
    /// Size in pixels.
    pub width: usize,
    pub height: usize,
    /// Pixels the mascot is drawn in, redrawn every animation frame.
    pub mascot: Region,
    /// Pixels the HUD is drawn in, redrawn on each sample.
    pub hud: Region,
    /// Top-left corner of the HUD block, in DIPs, on a whole pixel.
    pub block: (f32, f32),
    /// Left edge of the mascot cell, in DIPs.
    pub cell_left: f32,
    /// The mascot's ground line, in DIPs.
    pub ground: f32,
}

impl Layout {
    /// Lays the widget out at `scale` pixels per DIP around a HUD block of `block` DIPs
    /// (width, height), leaving room for everything the mascot draws around its cell.
    #[must_use]
    pub fn new(scale: f32, mascot: Extent, block: (f32, f32)) -> Self {
        let (block_width, block_height) = block;
        let centring = (block_height - CELL_DIP) / 2.0;

        // Sleep letters can rise above the cell; the block moves down only if they would
        // otherwise leave the window.
        let above_cell = (mascot.above - mascot.ground) * CELL_DIP;
        let block_top = snap(PAD + (above_cell - centring).max(0.0), scale);

        let cell_left = PAD + mascot.left * CELL_DIP;
        let block_left = snap(cell_left + CELL_DIP + GAP, scale);
        let ground = block_top + centring + mascot.ground * CELL_DIP;
        let bottom = (block_top + block_height).max(ground + mascot.below * CELL_DIP);

        let width = to_px(block_left + block_width + PAD, scale);
        let height = to_px(bottom + PAD, scale);
        let split = to_px(cell_left + CELL_DIP + GAP / 2.0, scale).min(width);

        Self {
            scale,
            width,
            height,
            mascot: Region {
                left: 0,
                top: 0,
                right: split,
                bottom: height,
            },
            hud: Region {
                left: split,
                top: 0,
                right: width,
                bottom: height,
            },
            block: (block_left, block_top),
            cell_left,
            ground,
        }
    }

    /// Size in pixels, as window calls take it.
    #[must_use]
    pub fn size(&self) -> (i32, i32) {
        let width = i32::try_from(self.width).unwrap_or(i32::MAX);
        let height = i32::try_from(self.height).unwrap_or(i32::MAX);

        (width, height)
    }
}

/// Pixels needed to hold `dips` at `scale`, rounded up.
fn to_px(dips: f32, scale: f32) -> usize {
    usize::try_from(round_isize((dips * scale).ceil())).unwrap_or(0)
}

/// `dips` moved forward to the next whole pixel at `scale`, so lines drawn at whole-DIP
/// offsets from it stay sharp at whole-number scales.
fn snap(dips: f32, scale: f32) -> f32 {
    (dips * scale).ceil() / scale
}

/// A distance in DIPs as whole pixels at `scale`, saturating at the ends of `i32`.
#[must_use]
pub fn dips_to_px(dips: f32, scale: f32) -> i32 {
    let px = round_isize(dips * scale);

    i32::try_from(px).unwrap_or(if px < 0 { i32::MIN } else { i32::MAX })
}

/// Top-left corner for a widget of `size` pixels kept `margin` pixels from the `anchor`
/// corner of `work`.
///
/// Saturates rather than overflowing, so an absurd margin puts the widget off screen instead
/// of wrapping it round to the other side.
#[must_use]
pub fn place(anchor: Anchor, work: ScreenRect, size: (i32, i32), margin: (i32, i32)) -> (i32, i32) {
    let (width, height) = size;
    let (margin_x, margin_y) = margin;
    let left = work.left.saturating_add(margin_x);
    let right = work.right.saturating_sub(margin_x).saturating_sub(width);
    let top = work.top.saturating_add(margin_y);
    let bottom = work.bottom.saturating_sub(margin_y).saturating_sub(height);

    match anchor {
        Anchor::TopLeft => (left, top),
        Anchor::TopRight => (right, top),
        Anchor::BottomLeft => (left, bottom),
        Anchor::BottomRight => (right, bottom),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: ScreenRect = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    const BLOCK: (f32, f32) = (176.0, 160.0);

    fn extent() -> Extent {
        Extent {
            ground: 0.92,
            left: 0.35,
            above: 0.97,
            below: 0.08,
        }
    }

    #[test]
    fn each_anchor_keeps_the_margin_from_its_corner() {
        let size = (300, 100);
        let margin = (24, 16);

        assert_eq!(place(Anchor::TopLeft, WORK, size, margin), (24, 16));
        assert_eq!(place(Anchor::TopRight, WORK, size, margin), (1596, 16));
        assert_eq!(place(Anchor::BottomLeft, WORK, size, margin), (24, 924));
        assert_eq!(place(Anchor::BottomRight, WORK, size, margin), (1596, 924));
    }

    #[test]
    fn placement_follows_a_work_area_that_does_not_start_at_zero() {
        let work = ScreenRect {
            left: 48,
            top: 30,
            right: 1280,
            bottom: 720,
        };

        assert_eq!(place(Anchor::TopLeft, work, (10, 10), (0, 0)), (48, 30));
        assert_eq!(
            place(Anchor::BottomRight, work, (10, 10), (0, 0)),
            (1270, 710)
        );
    }

    #[test]
    fn margins_scale_with_dpi() {
        assert_eq!(dips_to_px(24.0, 1.0), 24);
        assert_eq!(dips_to_px(24.0, 1.5), 36);
    }

    #[test]
    fn a_margin_beyond_i32_saturates_instead_of_wrapping() {
        let margin = dips_to_px(1.0e30, 4.0);

        assert_eq!(margin, i32::MAX);

        let size = (300, 100);
        let margins = (margin, margin);

        assert_eq!(
            place(Anchor::TopLeft, WORK, size, margins),
            (i32::MAX, i32::MAX)
        );
        assert_eq!(
            place(Anchor::BottomRight, WORK, size, margins),
            (-2_147_482_027, -2_147_482_707)
        );

        let left_of_primary = ScreenRect {
            left: -2560,
            top: -400,
            right: -640,
            bottom: 680,
        };

        assert_eq!(
            place(Anchor::TopRight, left_of_primary, size, margins),
            (i32::MIN, 2_147_483_247)
        );
    }

    #[test]
    fn mascot_and_hud_regions_split_the_widget_without_overlap() {
        let layout = Layout::new(1.25, extent(), BLOCK);

        assert_eq!(layout.mascot.left, 0);
        assert_eq!(layout.mascot.right, layout.hud.left);
        assert_eq!(layout.hud.right, layout.width);
        assert_eq!(layout.mascot.bottom, layout.height);
    }

    #[test]
    fn the_cell_is_centred_on_the_block_and_four_dips_from_it() {
        let layout = Layout::new(1.0, extent(), BLOCK);
        let cell_top = layout.ground - extent().ground * CELL_DIP;
        let (block_left, block_top) = layout.block;

        assert!((cell_top + CELL_DIP / 2.0 - (block_top + BLOCK.1 / 2.0)).abs() < 1e-4);
        assert!((block_left - (layout.cell_left + CELL_DIP) - 4.0).abs() < 1e-4);
    }

    #[test]
    fn letters_reaching_high_above_the_cell_push_everything_down() {
        let tall = Extent {
            above: 2.0,
            ..extent()
        };

        let layout = Layout::new(1.0, tall, BLOCK);

        assert!(layout.ground - tall.above * CELL_DIP >= PAD - 1e-4);
        assert!(layout.block.1 > PAD);
    }

    #[test]
    fn the_window_holds_the_block_and_the_resting_branch() {
        let layout = Layout::new(1.0, extent(), BLOCK);
        let (block_left, block_top) = layout.block;

        assert!(layout.cell_left >= extent().left * CELL_DIP);
        assert!(f32::from(u16::try_from(layout.width).unwrap_or(0)) >= block_left + BLOCK.0);
        assert!(f32::from(u16::try_from(layout.height).unwrap_or(0)) >= block_top + BLOCK.1);
    }

    #[test]
    fn the_block_starts_on_a_whole_pixel() {
        let layout = Layout::new(1.25, extent(), BLOCK);
        let (left, top) = layout.block;

        assert!((left * 1.25 - (left * 1.25).round()).abs() < 1e-3);
        assert!((top * 1.25 - (top * 1.25).round()).abs() < 1e-3);
    }

    #[test]
    fn doubling_the_scale_doubles_the_pixel_size() {
        let one = Layout::new(1.0, extent(), BLOCK);
        let two = Layout::new(2.0, extent(), BLOCK);

        assert!(two.width.abs_diff(one.width * 2) <= 1);
        assert!(two.height.abs_diff(one.height * 2) <= 1);
    }
}
