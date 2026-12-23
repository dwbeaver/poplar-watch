//! Ink: everything is drawn as coverage, then painted in one ink colour with a thin dark
//! outline so it stays legible on bright and dark wallpapers alike.

use std::fmt;

use crate::raster::{unit_to_byte, Disk, Mask, Region};

/// An opaque colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Rgb {
    /// The colour `0xRRGGBB`, as `#RRGGBB` is written. The top byte is ignored.
    #[must_use]
    pub const fn from_hex(value: u32) -> Self {
        let [_, red, green, blue] = value.to_be_bytes();

        Self { red, green, blue }
    }

    /// Parses `#RRGGBB`; the `#` is optional. `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.trim();
        let hex = hex.strip_prefix('#').unwrap_or(hex);

        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }

        let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();

        Some(Self {
            red: channel(0)?,
            green: channel(2)?,
            blue: channel(4)?,
        })
    }

    fn channels(self) -> [f32; 3] {
        [self.red, self.green, self.blue].map(f32::from)
    }
}

/// `#RRGGBB`, the form `parse` reads.
impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }
}

/// The two colours everything is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub ink: Rgb,
    pub outline: Rgb,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            ink: Rgb {
                red: 0xF4,
                green: 0xF4,
                blue: 0xF5,
            },
            outline: Rgb {
                red: 0x0B,
                green: 0x0F,
                blue: 0x14,
            },
        }
    }
}

impl Theme {
    /// Paints `region` of `pixels` (premultiplied `0xAARRGGBB`, same size as the masks).
    ///
    /// `coverage` is where ink goes. The outline colour shows from under the ink wherever
    /// `grown` (the coverage grown by the outline width) or `backing` (areas that must read
    /// as solid, such as the inside of the mascot's silhouette) is set.
    pub fn paint(
        self,
        coverage: &Mask,
        grown: &Mask,
        backing: &Mask,
        region: Region,
        pixels: &mut [u32],
    ) {
        let width = coverage.width();
        let region = region.clip(width, coverage.height());
        let ink = self.ink.channels();
        let dark = self.outline.channels();

        for y in region.top..region.bottom {
            for x in region.left..region.right {
                let index = y * width + x;
                let cover = coverage.pixels()[index];
                let grown_here = grown.pixels()[index];
                let backed = backing.pixels()[index];

                if grown_here == 0 && backed == 0 && cover == 0 {
                    pixels[index] = 0;
                    continue;
                }

                let cover = f32::from(cover) / 255.0;
                let outline = (f32::from(grown_here) / 255.0 / OUTLINE_FULL_FROM)
                    .min(1.0)
                    .max(f32::from(backed) / 255.0);
                let under = outline * (1.0 - cover);

                let [red, green, blue] =
                    [0, 1, 2].map(|c| (ink[c] * cover + dark[c] * under) / 255.0);

                pixels[index] = pack(cover + under, red, green, blue);
            }
        }
    }
}

/// Coverage from which the outline around ink is at full strength: the HUD's dim ink. Dim
/// text then gets the same dark edge as full ink and reads as solid grey on any wallpaper,
/// where an outline as faint as its ink would let a bright wallpaper wash it out. Fainter
/// ink (the graph's area, the dividers, fading sleep letters) keeps a proportionally
/// fainter outline.
const OUTLINE_FULL_FROM: f32 = crate::hud::DIM;

/// Outline width in DIPs.
const OUTLINE_DIP: f32 = 1.0;

/// Added to the outline radius in pixels. The disk's edge fades over a pixel, so at 1x a
/// plain one-pixel radius gives a glyph's direct neighbours only half the outline, which
/// washes out on bright wallpaper. This brings them close to full.
const OUTLINE_EDGE_PX: f32 = 0.4;

/// The disk coverage is grown by to make the outline.
#[must_use]
pub fn outline_disk(scale: f32) -> Disk {
    Disk::new(OUTLINE_DIP * scale.max(1.0) + OUTLINE_EDGE_PX)
}

/// Composites premultiplied pixels over an opaque background, leaving them opaque.
pub fn flatten(pixels: &mut [u32], background: Rgb) {
    let back = background.channels();

    for pixel in pixels {
        let [alpha, red, green, blue] = unpack(*pixel);
        let front = [red, green, blue];
        let [red, green, blue] = [0, 1, 2].map(|c| front[c] + back[c] / 255.0 * (1.0 - alpha));

        *pixel = pack(1.0, red, green, blue);
    }
}

/// Turns premultiplied pixels into ones with straight alpha, the form icons are made from.
pub(crate) fn unpremultiply(pixels: &mut [u32]) {
    for pixel in pixels {
        let [alpha, red, green, blue] = unpack(*pixel);

        if alpha > 0.0 {
            *pixel = pack(alpha, red / alpha, green / alpha, blue / alpha);
        }
    }
}

/// Packs premultiplied channels in 0.0..=1.0 into `0xAARRGGBB`.
fn pack(alpha: f32, red: f32, green: f32, blue: f32) -> u32 {
    u32::from_be_bytes([alpha, red, green, blue].map(unit_to_byte))
}

fn unpack(pixel: u32) -> [f32; 4] {
    pixel.to_be_bytes().map(|byte| f32::from(byte) / 255.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme {
            ink: Rgb {
                red: 255,
                green: 255,
                blue: 255,
            },
            outline: Rgb {
                red: 0,
                green: 0,
                blue: 0,
            },
        }
    }

    #[test]
    fn parses_hex_with_or_without_hash() {
        let expected = Some(Rgb {
            red: 0x1B,
            green: 0x3A,
            blue: 0x6B,
        });

        assert_eq!(Rgb::parse("#1B3A6B"), expected);
        assert_eq!(Rgb::parse("1b3a6b"), expected);
    }

    #[test]
    fn rejects_anything_but_six_hex_digits() {
        assert_eq!(Rgb::parse("#FFF"), None);
        assert_eq!(Rgb::parse("#GG0000"), None);
        assert_eq!(Rgb::parse("#챕챕챕"), None);
        assert_eq!(Rgb::parse(""), None);
    }

    #[test]
    fn covered_pixels_take_the_ink_and_grown_or_backed_pixels_the_outline() {
        let mut coverage = Mask::new(4, 1);
        coverage.set(0, 0, 255);
        let mut grown = Mask::new(4, 1);
        grown.set(0, 0, 255);
        grown.set(1, 0, 255);
        let mut backing = Mask::new(4, 1);
        backing.set(2, 0, 255);
        let mut pixels = [0x1234_5678; 4];

        let whole = Region {
            left: 0,
            top: 0,
            right: 4,
            bottom: 1,
        };

        theme().paint(&coverage, &grown, &backing, whole, &mut pixels);

        assert_eq!(pixels, [0xFFFF_FFFF, 0xFF00_0000, 0xFF00_0000, 0x0000_0000]);
    }

    #[test]
    fn partial_ink_over_full_outline_is_opaque_and_premultiplied() {
        let mut coverage = Mask::new(1, 1);
        coverage.set(0, 0, 128);
        let mut outline = Mask::new(1, 1);
        outline.set(0, 0, 255);
        let mut pixels = [0];

        let whole = Region {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };

        theme().paint(&coverage, &outline, &Mask::new(1, 1), whole, &mut pixels);

        assert_eq!(pixels, [0xFF80_8080]);
    }

    #[test]
    fn dim_ink_gets_a_full_outline_and_fainter_ink_a_fainter_one() {
        let coverage = Mask::new(2, 1);
        let mut grown = Mask::new(2, 1);
        grown.set(0, 0, unit_to_byte(crate::hud::DIM));
        grown.set(1, 0, unit_to_byte(crate::hud::DIVIDER_COVERAGE));
        let mut pixels = [0; 2];

        let whole = Region {
            left: 0,
            top: 0,
            right: 2,
            bottom: 1,
        };

        theme().paint(&coverage, &grown, &Mask::new(2, 1), whole, &mut pixels);

        let [beside_dim, beside_faint] = pixels.map(|pixel| pixel.to_be_bytes()[0]);

        assert_eq!(beside_dim, 255);
        assert!(beside_faint > 0 && beside_faint < 255, "{beside_faint}");
    }

    #[test]
    fn flatten_shows_the_background_through_transparent_pixels_only() {
        let mut pixels = [0x0000_0000, 0xFFFF_FFFF, 0x8080_8080];

        let background = Rgb {
            red: 0,
            green: 0,
            blue: 255,
        };

        flatten(&mut pixels, background);

        assert_eq!(pixels, [0xFF00_00FF, 0xFFFF_FFFF, 0xFF80_80FF]);
    }

    #[test]
    fn unpremultiplying_restores_the_colour_and_keeps_the_alpha() {
        let mut pixels = [0x0000_0000, 0xFF12_3456, 0x8080_4000];

        unpremultiply(&mut pixels);

        assert_eq!(pixels, [0x0000_0000, 0xFF12_3456, 0x80FF_8000]);
    }

    #[test]
    fn outline_is_one_dip_but_at_least_one_pixel() {
        assert_eq!(outline_disk(2.0).reach(), 2);
        assert_eq!(outline_disk(0.5).reach(), 1);
    }
}
