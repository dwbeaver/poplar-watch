//! The text block: CPU with its graph, RAM with its bar, and network rates, right-aligned.
//! Drawn as white coverage with GDI+; `theme` inks it afterwards.

use poplar_core::layout::BLOCK_WIDTH;
use poplar_core::metrics::history::{History, HISTORY_LEN};
use poplar_core::metrics::Sample;
use poplar_core::raster::dim_f32;
use poplar_win32::gdiplus::{Align, Face, Font, Graphics, Pen, SolidBrush};
use poplar_win32::Error;

// Rows, in DIPs from the top of the text block. Baselines sit a capital height below the
// row's top.
const CPU_BASELINE: f32 = 14.0;
const GRAPH_TOP: f32 = 20.0;
const GRAPH_HEIGHT: f32 = 15.0;
const RAM_BASELINE: f32 = 53.0;
const BAR_TOP: f32 = 58.0;
const BAR_HEIGHT: f32 = 2.0;
const NET_BASELINE: f32 = 75.0;

/// Right edges of the fixed columns, in DIPs from the block's left edge. Values are
/// right-aligned in them so changing digits never shift their neighbours sideways.
const RAM_DETAIL_RIGHT: f32 = BLOCK_WIDTH - 46.0;
const NET_DOWN_RIGHT: f32 = BLOCK_WIDTH - 80.0;

/// Em sizes in DIPs.
const VALUE_EM: f32 = 17.0;
const LABEL_EM: f32 = 10.0;
const DETAIL_EM: f32 = 12.5;

/// Coverage of the dimmer elements: labels, the RAM detail, the empty part of the bar.
const LABEL_OPACITY: f32 = 0.72;
const DETAIL_OPACITY: f32 = 0.86;
const TRACK_OPACITY: f32 = 0.32;

/// Width of the CPU graph line, in DIPs.
const GRAPH_LINE: f32 = 1.2;

/// Fonts and brushes for the text block, created once per scene.
#[derive(Debug)]
pub(crate) struct Hud {
    value: Font,
    label: Font,
    detail: Font,
    brush: SolidBrush,
    pen: Pen,
}

impl Hud {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self {
            value: Font::new(Face::Semibold, VALUE_EM)?,
            label: Font::new(Face::Regular, LABEL_EM)?,
            detail: Font::new(Face::Semibold, DETAIL_EM)?,
            brush: SolidBrush::new()?,
            pen: Pen::new(GRAPH_LINE)?,
        })
    }

    /// Draws the block with its top-left corner at `origin`, in DIPs.
    pub(crate) fn draw(
        &mut self,
        graphics: &mut Graphics,
        origin: (f32, f32),
        sample: &Sample,
        history: &History,
    ) -> Result<(), Error> {
        let (left, top) = origin;

        self.labels(graphics, left, top)?;
        self.values(graphics, left, top, sample)?;
        self.bar(graphics, left, top + BAR_TOP, sample.memory.used.fraction())?;

        self.graph(graphics, left, top + GRAPH_TOP, history)
    }

    /// The numbers: percentages, network rates, and the dimmer RAM detail.
    fn values(
        &mut self,
        graphics: &mut Graphics,
        left: f32,
        top: f32,
        sample: &Sample,
    ) -> Result<(), Error> {
        let right = left + BLOCK_WIDTH;
        let memory = sample.memory;
        self.brush.set_opacity(1.0)?;

        let cpu = format_args!("{:.0}%", sample.cpu.value());
        graphics.text(
            &self.value,
            &self.brush,
            Align::Right,
            (right, top + CPU_BASELINE),
            cpu,
        )?;

        let ram = format_args!("{:.0}%", memory.used.value());
        graphics.text(
            &self.value,
            &self.brush,
            Align::Right,
            (right, top + RAM_BASELINE),
            ram,
        )?;

        let down = format_args!("\u{2193} {}", sample.network.down);
        let down_at = (left + NET_DOWN_RIGHT, top + NET_BASELINE);
        graphics.text(&self.detail, &self.brush, Align::Right, down_at, down)?;

        let up = format_args!("\u{2191} {}", sample.network.up);
        graphics.text(
            &self.detail,
            &self.brush,
            Align::Right,
            (right, top + NET_BASELINE),
            up,
        )?;

        self.brush.set_opacity(DETAIL_OPACITY)?;

        let detail = format_args!("{:.1} / {:.1} GB", memory.used_gb, memory.total_gb);
        let detail_at = (left + RAM_DETAIL_RIGHT, top + RAM_BASELINE);

        graphics.text(&self.detail, &self.brush, Align::Right, detail_at, detail)
    }
    fn labels(&mut self, graphics: &mut Graphics, left: f32, top: f32) -> Result<(), Error> {
        self.brush.set_opacity(LABEL_OPACITY)?;

        for (label, baseline) in [
            ("CPU", CPU_BASELINE),
            ("RAM", RAM_BASELINE),
            ("NET", NET_BASELINE),
        ] {
            graphics.text(
                &self.label,
                &self.brush,
                Align::Left,
                (left, top + baseline),
                format_args!("{label}"),
            )?;
        }

        Ok(())
    }

    /// A thin bar: the used fraction solid, the rest faint so the full length reads.
    fn bar(
        &mut self,
        graphics: &mut Graphics,
        left: f32,
        top: f32,
        fraction: f32,
    ) -> Result<(), Error> {
        let filled = BLOCK_WIDTH * fraction.clamp(0.0, 1.0);

        self.brush.set_opacity(TRACK_OPACITY)?;
        graphics.fill_rect(
            &self.brush,
            (left + filled, top),
            (BLOCK_WIDTH - filled, BAR_HEIGHT),
        )?;

        self.brush.set_opacity(1.0)?;
        graphics.fill_rect(&self.brush, (left, top), (filled, BAR_HEIGHT))
    }

    /// A line through the history, 0% at the bottom and 100% at the top, oldest at the left.
    fn graph(
        &mut self,
        graphics: &mut Graphics,
        left: f32,
        top: f32,
        history: &History,
    ) -> Result<(), Error> {
        let step = BLOCK_WIDTH / dim_f32(HISTORY_LEN - 1);
        // Keep the line's own width inside the graph's box.
        let inset = GRAPH_LINE / 2.0;
        let usable = GRAPH_HEIGHT - GRAPH_LINE;

        let points = history.iter().enumerate().map(|(index, percent)| {
            let x = left + step * dim_f32(index);
            let y = top + inset + (1.0 - (percent / 100.0).clamp(0.0, 1.0)) * usable;
            (x, y)
        });

        graphics.polyline(&self.pen, points)
    }
}
