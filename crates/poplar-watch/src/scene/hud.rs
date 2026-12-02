//! The HUD block: CPU with its graph, RAM with its figures and bar, and network rates, each
//! beside its icon, laid out by `poplar_core::hud`. Drawn as white coverage with GDI+;
//! `theme` inks it afterwards.

use std::fmt;

use poplar_core::hud::icons::{Mark, GAUGE, GLOBE, GRID, LAYERS, STROKE};
use poplar_core::hud::{
    HudLayout, Rect, Section, TextLine, BAR_OUTLINE, DIM, DIVIDER_COVERAGE, GRAPH_AREA, GRAPH_LINE,
    NAME_GAP, RATE_GAP,
};
use poplar_core::metrics::history::{History, HISTORY_LEN};
use poplar_core::metrics::Sample;
use poplar_core::raster::dim_f32;
use poplar_win32::gdiplus::{Face, Font, Graphics, Pen, SolidBrush};
use poplar_win32::Error;

/// Fonts, brush and pens for the block, created once per scene.
#[derive(Debug)]
pub(crate) struct Hud {
    layout: HudLayout,
    title: Font,
    detail: Font,
    brush: SolidBrush,
    graph_pen: Pen,
    icon_pen: Pen,
    bar_pen: Pen,
    /// As wide as the bar is tall, so one round-capped line is the whole filled bar.
    bar_fill_pen: Pen,
}

impl Hud {
    pub(crate) fn new(layout: HudLayout) -> Result<Self, Error> {
        Ok(Self {
            title: Font::new(Face::Semibold, layout.cpu.title.em)?,
            detail: Font::new(Face::Semibold, layout.ram_detail.em)?,
            brush: SolidBrush::new()?,
            graph_pen: Pen::new(GRAPH_LINE)?,
            icon_pen: Pen::new(STROKE)?,
            bar_pen: Pen::new(BAR_OUTLINE)?,
            bar_fill_pen: Pen::new(layout.bar.height)?,
            layout,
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
        let at = |rect: Rect| Rect {
            left: origin.0 + rect.left,
            top: origin.1 + rect.top,
            ..rect
        };

        let layout = self.layout;
        let memory = sample.memory;

        let cpu = self.section(graphics, origin, layout.cpu, GAUGE, "CPU")?;
        self.value(graphics, cpu, format_args!("{:.0}%", sample.cpu.value()))?;

        let ram = self.section(graphics, origin, layout.ram, LAYERS, "RAM")?;
        self.value(graphics, ram, format_args!("{:.0}%", memory.used.value()))?;

        self.section(graphics, origin, layout.net, GLOBE, "NET")?;

        self.graph(graphics, at(layout.graph), history)?;

        let detail = format_args!("{:.1} / {:.1} GB", memory.used_gb, memory.total_gb);
        self.brush.set_opacity(DIM)?;

        line(
            graphics,
            &self.detail,
            &self.brush,
            origin,
            layout.ram_detail,
            detail,
        )?;

        self.bar(graphics, at(layout.bar), memory.used.fraction())?;
        self.rates(graphics, origin, sample)?;

        self.dividers(graphics, layout.dividers.map(at))
    }

    /// The icon and title line of a section, its name dim. Returns the left edge and
    /// baseline for its value.
    fn section(
        &mut self,
        graphics: &mut Graphics,
        origin: (f32, f32),
        section: Section,
        icon: &[Mark],
        name: &str,
    ) -> Result<(f32, f32), Error> {
        let box_origin = (origin.0 + section.icon.left, origin.1 + section.icon.top);
        self.brush.set_opacity(1.0)?;

        graphics.zoomed(box_origin, section.icon.width / GRID, |graphics| {
            draw_icon(graphics, &self.icon_pen, &self.brush, icon)
        })?;

        self.brush.set_opacity(DIM)?;

        line(
            graphics,
            &self.title,
            &self.brush,
            origin,
            section.title,
            format_args!("{name}"),
        )?;

        let name_width = graphics.measure(&self.title, format_args!("{name}"))?;

        Ok((
            origin.0 + section.title.left + name_width + NAME_GAP,
            origin.1 + section.title.baseline(),
        ))
    }

    /// A section's value at full ink, the same size and weight as its name.
    fn value(
        &mut self,
        graphics: &mut Graphics,
        at: (f32, f32),
        text: fmt::Arguments<'_>,
    ) -> Result<(), Error> {
        self.brush.set_opacity(1.0)?;

        graphics.text(&self.title, &self.brush, at, text)
    }

    /// The last minute of CPU load, 0% at the bottom and 100% at the top, oldest at the
    /// left: the area under the line faint, the line itself solid.
    fn graph(
        &mut self,
        graphics: &mut Graphics,
        area: Rect,
        history: &History,
    ) -> Result<(), Error> {
        let step = area.width / dim_f32(HISTORY_LEN - 1);
        // Keep the line's own width inside the graph's box.
        let inset = GRAPH_LINE / 2.0;
        let usable = area.height - GRAPH_LINE;

        let points = || {
            history.iter().enumerate().map(move |(index, percent)| {
                let x = area.left + step * dim_f32(index);
                let y = area.top + inset + (1.0 - (percent / 100.0).clamp(0.0, 1.0)) * usable;
                (x, y)
            })
        };

        let floor = [(area.right(), area.bottom()), (area.left, area.bottom())];

        self.brush.set_opacity(GRAPH_AREA)?;
        graphics.fill_polygon(&self.brush, points().chain(floor))?;

        graphics.polyline(&self.graph_pen, points())
    }

    /// A capsule outline filled from the left in proportion to `fraction`.
    fn bar(&mut self, graphics: &mut Graphics, bar: Rect, fraction: f32) -> Result<(), Error> {
        let radius = bar.height / 2.0;
        let middle = bar.top + radius;
        let (left_end, right_end) = (bar.left + radius, bar.right() - radius);

        // The outline's centre line, half a pen inside the bar.
        let outline = radius - BAR_OUTLINE / 2.0;
        let (top, bottom) = (middle - outline, middle + outline);

        graphics.arc(&self.bar_pen, (left_end, middle), outline, (90.0, 180.0))?;
        graphics.arc(&self.bar_pen, (right_end, middle), outline, (270.0, 180.0))?;
        graphics.polyline(&self.bar_pen, [(left_end, top), (right_end, top)])?;
        graphics.polyline(&self.bar_pen, [(left_end, bottom), (right_end, bottom)])?;

        let filled = bar.width * fraction.clamp(0.0, 1.0);
        let capsule = [(left_end, middle), (right_end, middle)];

        graphics.clipped((bar.left, bar.top), (filled, bar.height), |graphics| {
            graphics.polyline(&self.bar_fill_pen, capsule)
        })
    }

    /// Download then upload rate on one line.
    fn rates(
        &mut self,
        graphics: &mut Graphics,
        origin: (f32, f32),
        sample: &Sample,
    ) -> Result<(), Error> {
        let rates = self.layout.rates;
        let down = sample.network.down;
        self.brush.set_opacity(1.0)?;

        line(
            graphics,
            &self.detail,
            &self.brush,
            origin,
            rates,
            format_args!("\u{2193} {down}"),
        )?;

        let width = graphics.measure(&self.detail, format_args!("\u{2193} {down}"))?;
        let up_line = TextLine {
            left: rates.left + width + RATE_GAP,
            ..rates
        };

        let up = sample.network.up;

        line(
            graphics,
            &self.detail,
            &self.brush,
            origin,
            up_line,
            format_args!("\u{2191} {up}"),
        )
    }

    /// Faint lines between the sections, kept on whole pixel rows so they stay sharp.
    fn dividers(&mut self, graphics: &mut Graphics, dividers: [Rect; 2]) -> Result<(), Error> {
        let scale = graphics.scale();
        let snap = |dips: f32| (dips * scale).round() / scale;
        self.brush.set_opacity(DIVIDER_COVERAGE)?;

        for divider in dividers {
            let top = snap(divider.top);
            let height = snap(divider.height).max(1.0 / scale);

            graphics.fill_rect(&self.brush, (divider.left, top), (divider.width, height))?;
        }

        Ok(())
    }
}

/// One line of text placed by `at`, offset by `origin`.
fn line(
    graphics: &mut Graphics,
    font: &Font,
    brush: &SolidBrush,
    origin: (f32, f32),
    at: TextLine,
    text: fmt::Arguments<'_>,
) -> Result<(), Error> {
    graphics.text(
        font,
        brush,
        (origin.0 + at.left, origin.1 + at.baseline()),
        text,
    )
}

/// Draws an icon's marks in grid units; the caller has zoomed the grid onto the icon box.
fn draw_icon(
    graphics: &mut Graphics,
    pen: &Pen,
    brush: &SolidBrush,
    icon: &[Mark],
) -> Result<(), Error> {
    for &mark in icon {
        match mark {
            Mark::Arc {
                centre,
                radius,
                start,
                sweep,
            } => graphics.arc(pen, centre, radius, (start, sweep))?,
            Mark::Line(from, to) => graphics.polyline(pen, [from, to])?,
            Mark::Polyline(points) => graphics.polyline(pen, points.iter().copied())?,
            Mark::Polygon(points) => graphics.polygon(pen, points.iter().copied())?,
            Mark::Circle { centre, radius } => graphics.circle(pen, centre, radius)?,
            Mark::Bezier(points) => graphics.bezier(pen, points)?,
            Mark::Dot { centre, radius } => graphics.fill_circle(brush, centre, radius)?,
        }
    }

    Ok(())
}
