//! The HUD block's geometry, in DIPs from its top-left corner.
//!
//! CPU, RAM and NET sections are stacked top to bottom with a thin divider between them.
//! Each has an icon on the left, and beside it a title line (name and value) over a body:
//! the CPU graph, the RAM detail and bar, or the network rates.
//!
//! Also the coverage each element is drawn at, since the HUD is drawn as coverage and inked
//! afterwards.

pub mod icons;

/// Width of the block.
pub const BLOCK_WIDTH: f32 = 176.0;

/// Space above and below each section's content.
const PADDING: f32 = 5.0;

/// Height of the divider lines between sections.
const DIVIDER: f32 = 1.0;

/// Side of the square icons, how far below the content top they start, and the space
/// between an icon and its section body.
const ICON: f32 = 18.0;
const ICON_DROP: f32 = 2.0;
const ICON_GAP: f32 = 8.0;

/// Left edge and width of the section bodies, right of the icons.
const BODY_LEFT: f32 = ICON + ICON_GAP;
const BODY_WIDTH: f32 = BLOCK_WIDTH - BODY_LEFT;

/// Title lines: height and Segoe UI Semibold em size.
const TITLE_HEIGHT: f32 = 20.0;
const TITLE_EM: f32 = 14.5;

/// Detail lines (RAM figures, network rates): height and Segoe UI Semibold em size.
const DETAIL_HEIGHT: f32 = 16.0;
const DETAIL_EM: f32 = 11.5;

/// The CPU graph: space above it, and its height.
const GRAPH_GAP: f32 = 3.0;
const GRAPH_HEIGHT: f32 = 20.0;

/// The RAM bar: space above it, its height, and space below it.
const BAR_GAP: f32 = 5.0;
const BAR_HEIGHT: f32 = 6.0;
const BAR_AFTER: f32 = 2.0;

/// Space between a section's name and its value.
pub const NAME_GAP: f32 = 6.0;

/// Space between the download and upload rates.
pub const RATE_GAP: f32 = 12.0;

/// Coverage of the dim elements: section names and the RAM detail.
pub const DIM: f32 = 0.72;

/// Coverage of the area under the CPU graph line.
pub const GRAPH_AREA: f32 = 0.38;

/// Coverage of the dividers.
pub const DIVIDER_COVERAGE: f32 = 0.30;

/// Width of the CPU graph line.
pub const GRAPH_LINE: f32 = 1.4;

/// Width of the RAM bar's outline.
pub const BAR_OUTLINE: f32 = 1.0;

/// Segoe UI's ascent and descent per em (2210 and 514 of 2048 font units), which set where
/// the baseline goes so text is centred in its line the way a browser would centre it.
const ASCENT: f32 = 2210.0 / 2048.0;
const DESCENT: f32 = 514.0 / 2048.0;

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[must_use]
    pub fn right(self) -> f32 {
        self.left + self.width
    }

    #[must_use]
    pub fn bottom(self) -> f32 {
        self.top + self.height
    }
}

/// A line of left-aligned text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLine {
    pub left: f32,
    pub top: f32,
    pub height: f32,
    /// Em size of the font.
    pub em: f32,
}

impl TextLine {
    #[must_use]
    pub fn bottom(self) -> f32 {
        self.top + self.height
    }

    /// The baseline, placed so the font's ascent and descent are centred in the line.
    #[must_use]
    pub fn baseline(self) -> f32 {
        self.top + (self.height - (ASCENT + DESCENT) * self.em) / 2.0 + ASCENT * self.em
    }
}

/// One of the three sections: its extent including padding, its icon and its title line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    pub top: f32,
    pub height: f32,
    pub icon: Rect,
    pub title: TextLine,
}

impl Section {
    /// A section starting at `top`, its height not yet known.
    fn starting_at(top: f32) -> Self {
        let content = top + PADDING;

        Self {
            top,
            height: 0.0,
            icon: Rect {
                left: 0.0,
                top: content + ICON_DROP,
                width: ICON,
                height: ICON,
            },
            title: TextLine {
                left: BODY_LEFT,
                top: content,
                height: TITLE_HEIGHT,
                em: TITLE_EM,
            },
        }
    }

    /// The section closed off with its padding after content that ends at `content_bottom`.
    fn ending_at(self, content_bottom: f32) -> Self {
        Self {
            height: content_bottom + PADDING - self.top,
            ..self
        }
    }

    #[must_use]
    pub fn bottom(self) -> f32 {
        self.top + self.height
    }

    /// Top of the body, under the title line.
    fn body_top(self) -> f32 {
        self.title.bottom()
    }
}

/// Every element of the block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudLayout {
    pub cpu: Section,
    pub graph: Rect,
    pub ram: Section,
    pub ram_detail: TextLine,
    pub bar: Rect,
    pub net: Section,
    pub rates: TextLine,
    /// Between CPU and RAM, and between RAM and NET.
    pub dividers: [Rect; 2],
    /// Height of the whole block.
    pub height: f32,
}

impl HudLayout {
    /// Stacks the sections from the top of the block.
    #[must_use]
    pub fn new() -> Self {
        let divider_at = |top: f32| Rect {
            left: 0.0,
            top,
            width: BLOCK_WIDTH,
            height: DIVIDER,
        };

        let body = |top: f32, height: f32| Rect {
            left: BODY_LEFT,
            top,
            width: BODY_WIDTH,
            height,
        };

        let detail_line = |top: f32| TextLine {
            left: BODY_LEFT,
            top,
            height: DETAIL_HEIGHT,
            em: DETAIL_EM,
        };

        let cpu = Section::starting_at(0.0);
        let graph = body(cpu.body_top() + GRAPH_GAP, GRAPH_HEIGHT);
        let cpu = cpu.ending_at(graph.bottom());
        let first_divider = divider_at(cpu.bottom());

        let ram = Section::starting_at(first_divider.bottom());
        let ram_detail = detail_line(ram.body_top());
        let bar = body(ram_detail.bottom() + BAR_GAP, BAR_HEIGHT);
        let ram = ram.ending_at(bar.bottom() + BAR_AFTER);
        let second_divider = divider_at(ram.bottom());

        let net = Section::starting_at(second_divider.bottom());
        let rates = detail_line(net.body_top());
        let net = net.ending_at(rates.bottom());

        Self {
            cpu,
            graph,
            ram,
            ram_detail,
            bar,
            net,
            rates,
            dividers: [first_divider, second_divider],
            height: net.bottom(),
        }
    }
}

impl Default for HudLayout {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> HudLayout {
        HudLayout::new()
    }

    #[test]
    fn sections_and_dividers_tile_the_block_without_gaps() {
        let hud = layout();
        let [first, second] = hud.dividers;

        let edges = [
            (0.0, hud.cpu.top),
            (hud.cpu.bottom(), first.top),
            (first.bottom(), hud.ram.top),
            (hud.ram.bottom(), second.top),
            (second.bottom(), hud.net.top),
            (hud.net.bottom(), hud.height),
        ];

        for (upper, lower) in edges {
            assert!((upper - lower).abs() < 1e-4, "{upper} then {lower}");
        }
    }

    #[test]
    fn the_approved_design_is_160_dips_tall() {
        // CPU 5 + 20 + 3 + 20 + 5, RAM 5 + 20 + 16 + 5 + 6 + 2 + 5, NET 5 + 20 + 16 + 5, and
        // two dividers.
        assert!((layout().height - 160.0).abs() < 1e-4);
    }

    #[test]
    fn each_body_stays_inside_its_section_padding_and_right_of_the_icon() {
        let hud = layout();

        let bodies = [
            (hud.cpu, hud.graph.top, hud.graph.bottom(), hud.graph.left),
            (hud.ram, hud.ram_detail.top, hud.bar.bottom(), hud.bar.left),
            (hud.net, hud.rates.top, hud.rates.bottom(), hud.rates.left),
        ];

        for (section, top, bottom, left) in bodies {
            assert!(top >= section.title.bottom() - 1e-4);
            assert!(bottom <= section.bottom() - PADDING + 1e-4);
            assert!(left >= section.icon.right() + ICON_GAP - 1e-4);
            assert!(section.icon.bottom() <= section.bottom() - PADDING);
        }
    }

    #[test]
    fn bodies_reach_the_right_edge_of_the_block() {
        let hud = layout();

        assert!((hud.graph.right() - BLOCK_WIDTH).abs() < 1e-4);
        assert!((hud.bar.right() - BLOCK_WIDTH).abs() < 1e-4);
    }

    #[test]
    fn text_sits_centred_in_its_line() {
        let line = layout().cpu.title;
        let taller = TextLine {
            height: line.height + 4.0,
            ..line
        };

        assert!((taller.baseline() - line.baseline() - 2.0).abs() < 1e-4);

        let descent_room = line.bottom() - line.baseline();

        assert!(
            descent_room > 0.0 && descent_room < line.height / 2.0,
            "baseline in the lower half: {descent_room}"
        );
    }
}
