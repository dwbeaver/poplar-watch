//! Where everything goes: the widget's size and regions at a given scale, and where on
//! screen it sits.
//!
//! The mascot cell is on the left, the HUD text block on the right, and the bottom of the
//! text block is the mascot's ground line.

use crate::config::Anchor;
use crate::mascot::{Extent, CELL_DIP};
use crate::raster::{round_isize, Region};

/// Clear border around everything drawn, in DIPs: room for the outline and antialiasing.
const PAD: f32 = 4.0;

/// Space between the mascot cell and the HUD text block, in DIPs.
const GAP: f32 = 12.0;

/// Size of the HUD text block, in DIPs. `ui::hud` lays its rows out inside it.
pub const BLOCK_WIDTH: f32 = 176.0;
pub(crate) const BLOCK_HEIGHT: f32 = 78.0;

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
    /// Top-left corner of the HUD text block, in DIPs.
    pub block: (f32, f32),
    /// Left edge of the mascot cell, in DIPs.
    pub cell_left: f32,
    /// The ground line shared by the mascot and the bottom of the text block, in DIPs.
    pub ground: f32,
}

impl Layout {
    /// Lays the widget out at `scale` pixels per DIP, leaving room for everything the
    /// mascot draws around its cell.
    #[must_use]
    pub fn new(scale: f32, mascot: Extent) -> Self {
        let cell_left = PAD + mascot.left * CELL_DIP;
        let block_left = cell_left + CELL_DIP + GAP;
        let ground = PAD + (mascot.above * CELL_DIP).max(BLOCK_HEIGHT);
        let width = to_px(block_left + BLOCK_WIDTH + PAD, scale);
        let height = to_px(ground + mascot.below * CELL_DIP + PAD, scale);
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
            block: (block_left, ground - BLOCK_HEIGHT),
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

/// A distance in DIPs as whole pixels at `scale`.
#[must_use]
pub fn dips_to_px(dips: f32, scale: f32) -> i32 {
    i32::try_from(round_isize(dips * scale)).unwrap_or(0)
}

/// Top-left corner for a widget of `size` pixels kept `margin` pixels from the `anchor`
/// corner of `work`.
#[must_use]
pub fn place(anchor: Anchor, work: ScreenRect, size: (i32, i32), margin: (i32, i32)) -> (i32, i32) {
    let (width, height) = size;
    let (margin_x, margin_y) = margin;
    let left = work.left + margin_x;
    let right = work.right - margin_x - width;
    let top = work.top + margin_y;
    let bottom = work.bottom - margin_y - height;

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

    fn extent() -> Extent {
        Extent {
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
    fn mascot_and_hud_regions_split_the_widget_without_overlap() {
        let layout = Layout::new(1.25, extent());

        assert_eq!(layout.mascot.left, 0);
        assert_eq!(layout.mascot.right, layout.hud.left);
        assert_eq!(layout.hud.right, layout.width);
        assert_eq!(layout.mascot.bottom, layout.height);
    }

    #[test]
    fn text_block_and_mascot_stand_on_one_ground_line() {
        let layout = Layout::new(1.0, extent());

        assert!((layout.block.1 + BLOCK_HEIGHT - layout.ground).abs() < 1e-4);
        assert!(
            layout.ground >= extent().above * CELL_DIP,
            "room above for the mascot"
        );

        assert!(
            layout.block.0 > layout.cell_left + CELL_DIP,
            "text right of the cell"
        );
    }

    #[test]
    fn doubling_the_scale_doubles_the_pixel_size() {
        let one = Layout::new(1.0, extent());
        let two = Layout::new(2.0, extent());

        assert!(two.width.abs_diff(one.width * 2) <= 1);
        assert!(two.height.abs_diff(one.height * 2) <= 1);
    }
}
