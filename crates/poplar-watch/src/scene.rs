//! One frame of the whole widget, drawn the same way for the window and for snapshots.
//!
//! The HUD and the mascot are drawn as coverage into their own regions, then `theme` turns
//! coverage into inked, outlined pixels. The HUD is redrawn when a sample arrives; the mascot
//! region on every animation frame.

mod hud;

use std::path::Path;

use self::hud::Hud;
use poplar_core::hud::{HudLayout, BLOCK_WIDTH};
use poplar_core::layout::Layout;
use poplar_core::mascot::animation::Letter;
use poplar_core::mascot::compose::{compose, extent, Canvas, Placement};
use poplar_core::mascot::sprites::SpriteSet;
use poplar_core::mascot::state::Frame;
use poplar_core::mascot::CELL_DIP;
use poplar_core::metrics::history::History;
use poplar_core::metrics::Sample;
use poplar_core::raster::{round_isize, signed, unit_to_byte, Disk, Mask, Region};
use poplar_core::theme::{flatten, outline_disk, Rgb, Theme};
use poplar_win32::gdiplus::{Face, Font, SolidBrush};
use poplar_win32::surface::Surface;
use poplar_win32::Error;

/// Em size the sleep letters' font is created at; each letter is drawn magnified from it.
const LETTER_EM: f32 = 16.0;

/// Capital height of Segoe UI Bold as a fraction of the em.
const LETTER_CAP_HEIGHT: f32 = 0.7;

/// Letters fainter than this are skipped.
const INVISIBLE: f32 = 0.004;

/// The widget's pixels and everything needed to redraw them.
#[derive(Debug)]
pub(crate) struct Scene {
    layout: Layout,
    theme: Theme,
    surface: Surface,
    hud: Hud,
    letter_font: Font,
    letter_brush: SolidBrush,
    sprites: SpriteSet,
    canvas: Canvas,
    /// Where ink goes, for the whole widget.
    coverage: Mask,
    /// Areas that show the outline colour regardless of coverage.
    backing: Mask,
    /// Coverage grown by the outline width.
    outline: Mask,
    outline_disk: Disk,
}

impl Scene {
    pub(crate) fn new(scale: f32, theme: Theme) -> Result<Self, Error> {
        let hud = HudLayout::new();
        let layout = Layout::new(scale, extent(), (BLOCK_WIDTH, hud.height));
        let (width, height) = (layout.width, layout.height);

        Ok(Self {
            surface: Surface::new(width, height, scale)?,
            hud: Hud::new(hud)?,
            letter_font: Font::new(Face::Bold, LETTER_EM)?,
            letter_brush: SolidBrush::new()?,
            sprites: SpriteSet::new(CELL_DIP * scale),
            canvas: Canvas::new(layout.mascot.width(), layout.mascot.height()),
            coverage: Mask::new(width, height),
            backing: Mask::new(width, height),
            outline: Mask::new(width, height),
            outline_disk: outline_disk(scale),
            layout,
            theme,
        })
    }

    pub(crate) fn layout(&self) -> &Layout {
        &self.layout
    }

    pub(crate) fn surface(&self) -> &Surface {
        &self.surface
    }

    /// Repaints everything already drawn in new colours.
    pub(crate) fn set_theme(&mut self, theme: Theme) -> Result<(), Error> {
        self.theme = theme;

        let whole = Region {
            left: 0,
            top: 0,
            right: self.layout.width,
            bottom: self.layout.height,
        };

        self.ink(whole)
    }

    pub(crate) fn draw_hud(&mut self, sample: &Sample, history: &History) -> Result<(), Error> {
        let region = self.layout.hud;
        clear(self.surface.pixels_mut()?, self.layout.width, region);

        let graphics = self.surface.graphics();
        self.hud
            .draw(graphics, self.layout.block, sample, history)?;

        let pixels = self.surface.pixels_mut()?;
        let width = self.layout.width;

        for y in region.top..region.bottom {
            for x in region.left..region.right {
                let index = y * width + x;

                self.coverage.pixels_mut()[index] = alpha(pixels[index]);
                self.backing.pixels_mut()[index] = 0;
            }
        }

        self.ink(region)
    }

    pub(crate) fn draw_mascot(&mut self, frame: &Frame) -> Result<(), Error> {
        let region = self.layout.mascot;
        let scale = self.layout.scale;

        let placement = Placement {
            cell_left: round_isize(self.layout.cell_left * scale) - signed(region.left),
            ground: round_isize(self.layout.ground * scale) - signed(region.top),
        };

        compose(frame, &self.sprites, placement, &mut self.canvas);
        clear(self.surface.pixels_mut()?, self.layout.width, region);

        if let Some(letters) = frame.letters {
            self.draw_letters(&letters)?;
        }

        self.merge_mascot(region)?;

        self.ink(region)
    }

    /// Draws the sleep letters with GDI+ into the cleared mascot region.
    fn draw_letters(&mut self, letters: &[Letter]) -> Result<(), Error> {
        for letter in letters.iter().filter(|letter| letter.opacity > INVISIBLE) {
            let position = (
                self.layout.cell_left + letter.left * CELL_DIP,
                self.layout.ground - letter.baseline * CELL_DIP,
            );

            let zoom = letter.height * CELL_DIP / LETTER_CAP_HEIGHT / LETTER_EM;
            self.letter_brush.set_opacity(letter.opacity)?;

            let (font, brush) = (&self.letter_font, &self.letter_brush);

            self.surface.graphics().zoomed(position, zoom, |graphics| {
                graphics.text(font, brush, (0.0, 0.0), format_args!("{}", letter.glyph))
            })?;
        }

        Ok(())
    }

    /// Lays the letters already drawn in `region` over the composited mascot, as coverage,
    /// and takes the mascot's backing.
    fn merge_mascot(&mut self, region: Region) -> Result<(), Error> {
        let pixels = self.surface.pixels_mut()?;
        let width = self.layout.width;
        let canvas_width = self.canvas.art.width();

        for y in region.top..region.bottom {
            for x in region.left..region.right {
                let index = y * width + x;
                let canvas_index = (y - region.top) * canvas_width + (x - region.left);
                let letters = f32::from(alpha(pixels[index])) / 255.0;
                let mascot = f32::from(self.canvas.art.pixels()[canvas_index]) / 255.0;

                self.coverage.pixels_mut()[index] =
                    unit_to_byte(letters + mascot * (1.0 - letters));
                self.backing.pixels_mut()[index] = self.canvas.backing.pixels()[canvas_index];
            }
        }

        Ok(())
    }
    /// Turns the coverage of `region`, plus an outline's width around it, into pixels.
    fn ink(&mut self, region: Region) -> Result<(), Error> {
        let area = region.expand(
            self.outline_disk.reach(),
            self.layout.width,
            self.layout.height,
        );

        self.outline_disk
            .dilate(&self.coverage, area, &mut self.outline);

        self.theme.paint(
            &self.coverage,
            &self.outline,
            &self.backing,
            area,
            self.surface.pixels_mut()?,
        );

        Ok(())
    }

    /// Composites the widget over an opaque background and writes it as a PNG.
    pub(crate) fn save_png_over(&mut self, background: Rgb, path: &Path) -> Result<(), Error> {
        flatten(self.surface.pixels_mut()?, background);

        self.surface.save_png(path)
    }
}

/// Alpha of a premultiplied `0xAARRGGBB` pixel.
fn alpha(pixel: u32) -> u8 {
    pixel.to_be_bytes()[0]
}

fn clear(pixels: &mut [u32], width: usize, region: Region) {
    for y in region.top..region.bottom {
        pixels[y * width + region.left..y * width + region.right].fill(0);
    }
}
