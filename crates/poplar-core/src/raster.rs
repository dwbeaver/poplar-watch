//! Single-channel 8-bit coverage masks and the raster operations the widget needs on them:
//! area resampling, bilinear sampling and a square max filter.
//!
//! `build.rs` compiles this file too, so it depends on nothing else in the crate.

/// An 8-bit coverage image, row-major: 0 is transparent, 255 fully covered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Mask {
    /// A fully transparent mask.
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// Coverage at a pixel. Coordinates outside the mask read as transparent.
    #[must_use]
    pub fn get(&self, x: isize, y: isize) -> u8 {
        match (usize::try_from(x), usize::try_from(y)) {
            (Ok(x), Ok(y)) if x < self.width && y < self.height => self.pixels[y * self.width + x],
            _ => 0,
        }
    }

    pub fn set(&mut self, x: usize, y: usize, value: u8) {
        self.pixels[y * self.width + x] = value;
    }

    /// Replaces the contents with `src` placed with its top-left corner at `(left, top)`,
    /// clipped; everything else becomes transparent.
    pub fn place(&mut self, src: &Mask, (left, top): (isize, isize)) {
        self.pixels.fill(0);

        let first_x = left.max(0);
        let end_x = (left + signed(src.width)).min(signed(self.width));

        let (Ok(first_x), Ok(end_x)) = (usize::try_from(first_x), usize::try_from(end_x)) else {
            return;
        };

        if first_x >= end_x {
            return;
        }

        let src_x = usize::try_from(signed(first_x) - left).unwrap_or(0);
        let len = end_x - first_x;

        for (row, line) in src.pixels.chunks_exact(src.width.max(1)).enumerate() {
            let Ok(y) = usize::try_from(top + signed(row)) else {
                continue;
            };

            if y >= self.height {
                break;
            }

            let to = y * self.width + first_x;
            self.pixels[to..to + len].copy_from_slice(&line[src_x..src_x + len]);
        }
    }

    /// Bilinear coverage in 0.0..=1.0 at a point in pixel units, where pixel `(i, j)` covers
    /// `i..i + 1` by `j..j + 1`. Outside the mask counts as transparent.
    #[must_use]
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let fx = x - 0.5;
        let fy = y - 0.5;
        let left = fx.floor();
        let top = fy.floor();
        let tx = fx - left;
        let ty = fy - top;
        let left = floor_isize(left);
        let top = floor_isize(top);

        let at = |dx: isize, dy: isize| f32::from(self.get(left + dx, top + dy));
        let upper = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
        let lower = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;

        (upper + (lower - upper) * ty) / 255.0
    }
}

/// A rectangle of pixels; `right` and `bottom` are exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Region {
    #[must_use]
    pub fn width(self) -> usize {
        self.right.saturating_sub(self.left)
    }

    #[must_use]
    pub fn height(self) -> usize {
        self.bottom.saturating_sub(self.top)
    }

    /// Grows the region by `by` on every side, staying inside a `width` x `height` image.
    #[must_use]
    pub fn expand(self, by: usize, width: usize, height: usize) -> Self {
        Self {
            left: self.left.saturating_sub(by),
            top: self.top.saturating_sub(by),
            right: self.right + by,
            bottom: self.bottom + by,
        }
        .clip(width, height)
    }

    pub(crate) fn clip(self, width: usize, height: usize) -> Self {
        let right = self.right.min(width);
        let bottom = self.bottom.min(height);

        Self {
            left: self.left.min(right),
            top: self.top.min(bottom),
            right,
            bottom,
        }
    }
}

/// Area-averages part of an 8-bit image into a new `width` x `height` mask.
///
/// `src` is `src_width` pixels wide. Output pixel `(i, j)` averages the source area that
/// starts at `origin + (i, j) / scale`, so `scale` is output pixels per source pixel. Source
/// pixels outside the image count as transparent. Enlarging works but gives hard edges, since
/// each output pixel then covers less than one source pixel.
pub(crate) fn resample(
    src: &[u8],
    src_width: usize,
    origin: (f32, f32),
    scale: f32,
    width: usize,
    height: usize,
) -> Mask {
    let src_height = src.len().checked_div(src_width).unwrap_or(0);
    let columns = taps(origin.0, scale, width, src_width);
    let rows = taps(origin.1, scale, height, src_height);

    let mut horizontal = vec![0.0_f32; width * src_height];

    for (y, line) in src.chunks_exact(src_width.max(1)).enumerate() {
        let out = &mut horizontal[y * width..(y + 1) * width];

        for (value, tap) in out.iter_mut().zip(&columns) {
            *value = tap.apply(|j| f32::from(line[j]));
        }
    }

    let mut out = Mask::new(width, height);

    for (y, tap) in rows.iter().enumerate() {
        for x in 0..width {
            let value = tap.apply(|j| horizontal[j * width + x]);
            out.set(x, y, unit_to_byte(value / 255.0));
        }
    }

    out
}

/// The source pixels one output pixel averages, and their weights.
struct Tap {
    first: usize,
    weights: Vec<f32>,
}

impl Tap {
    fn apply(&self, value: impl Fn(usize) -> f32) -> f32 {
        self.weights
            .iter()
            .enumerate()
            .map(|(k, weight)| weight * value(self.first + k))
            .sum()
    }
}

fn taps(origin: f32, scale: f32, out_len: usize, src_len: usize) -> Vec<Tap> {
    (0..out_len)
        .map(|i| {
            let start = origin + dim_f32(i) / scale;
            let end = origin + dim_f32(i + 1) / scale;
            let first = usize::try_from(floor_isize(start)).unwrap_or(0);
            let last = usize::try_from(floor_isize(end.ceil())).map_or(0, |last| last.min(src_len));

            let weights = (first..last.max(first))
                .map(|j| {
                    let pixel = dim_f32(j);
                    let overlap = end.min(pixel + 1.0) - start.max(pixel);
                    overlap.max(0.0) * scale
                })
                .collect();

            Tap { first, weights }
        })
        .collect()
}

/// A round neighbourhood whose edge fades over one pixel, for growing coverage outwards.
#[derive(Debug, Clone)]
pub struct Disk {
    taps: Vec<DiskTap>,
    reach: usize,
}

/// One pixel of a disk: its offset from the centre and its weight out of 255.
#[derive(Debug, Clone, Copy)]
struct DiskTap {
    dx: isize,
    dy: isize,
    weight: u16,
}

impl DiskTap {
    fn apply(self, coverage: u8) -> u8 {
        let weighted = (u16::from(coverage) * self.weight + 127) / 255;

        u8::try_from(weighted).unwrap_or(u8::MAX)
    }
}

impl Disk {
    /// A disk of `radius` pixels.
    #[must_use]
    pub fn new(radius: f32) -> Self {
        let reach = usize::try_from(floor_isize(radius + 0.5).max(0)).unwrap_or(0);
        let span = signed(reach);
        let mut taps = Vec::new();

        for dy in -span..=span {
            for dx in -span..=span {
                let distance = dim_f32(dx.unsigned_abs()).hypot(dim_f32(dy.unsigned_abs()));
                let weight = u16::from(unit_to_byte(radius + 0.5 - distance));

                if weight > 0 {
                    taps.push(DiskTap { dx, dy, weight });
                }
            }
        }

        Self { taps, reach }
    }

    /// How many pixels beyond a covered pixel the disk can spread it.
    #[must_use]
    pub fn reach(&self) -> usize {
        self.reach
    }

    /// Writes into `region` of `out` the coverage of `src` grown by the disk: each pixel
    /// takes the strongest neighbour, weighted by where it falls in the disk. `out` must have
    /// the size of `src`; pixels outside `region` are left alone.
    pub fn dilate(&self, src: &Mask, region: Region, out: &mut Mask) {
        let (width, height) = (src.width, src.height);
        let region = region.clip(width, height);
        let stride = signed(width);

        for y in region.top..region.bottom {
            let rows_inside = y >= self.reach && y + self.reach < height;

            for x in region.left..region.right {
                let index = y * width + x;
                let inside = rows_inside && x >= self.reach && x + self.reach < width;

                let peak = if src.pixels[index] == u8::MAX {
                    u8::MAX
                } else if inside {
                    // Every tap lands inside the image, so plain offsets are in bounds.
                    self.taps
                        .iter()
                        .map(|tap| {
                            tap.apply(
                                src.pixels[index.wrapping_add_signed(tap.dy * stride + tap.dx)],
                            )
                        })
                        .max()
                        .unwrap_or(0)
                } else {
                    let (cx, cy) = (signed(x), signed(y));
                    self.taps
                        .iter()
                        .map(|tap| tap.apply(src.get(cx + tap.dx, cy + tap.dy)))
                        .max()
                        .unwrap_or(0)
                };

                out.pixels[index] = peak;
            }
        }
    }
}

/// A pixel index as a signed coordinate.
#[must_use]
pub fn signed(index: usize) -> isize {
    isize::try_from(index).unwrap_or(isize::MAX)
}

/// A pixel count or index as `f32`.
#[expect(
    clippy::cast_precision_loss,
    reason = "image sizes stay far below 2^24, where every integer is exact in f32"
)]
#[must_use]
pub fn dim_f32(n: usize) -> f32 {
    n as f32
}

/// `v.floor()` as an integer pixel coordinate.
#[expect(
    clippy::cast_possible_truncation,
    reason = "pixel coordinates are far inside the isize range; a value outside it saturates, \
              which every caller treats as off-image"
)]
pub(crate) fn floor_isize(v: f32) -> isize {
    v.floor() as isize
}

/// `v.round()` as an integer pixel coordinate.
#[must_use]
pub fn round_isize(v: f32) -> isize {
    floor_isize(v + 0.5)
}

/// Coverage in 0.0..=1.0 as a byte.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to 0.0..=255.0 before the cast"
)]
#[must_use]
pub fn unit_to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(width: usize, rows: &[&[u8]]) -> Mask {
        let mut mask = Mask::new(width, rows.len());

        for (out, &value) in mask.pixels_mut().iter_mut().zip(rows.concat().iter()) {
            *out = value;
        }

        mask
    }

    #[test]
    fn halving_averages_each_two_by_two_block() {
        let src = mask(
            4,
            &[
                &[255, 255, 0, 0],
                &[255, 255, 0, 255],
                &[0, 0, 0, 0],
                &[0, 0, 0, 0],
            ],
        );

        let out = resample(src.pixels(), 4, (0.0, 0.0), 0.5, 2, 2);

        assert_eq!(out.pixels(), &[255, 64, 0, 0]);
    }

    #[test]
    fn resampling_past_the_edge_reads_transparent() {
        let src = mask(2, &[&[255, 255], &[255, 255]]);

        let out = resample(src.pixels(), 2, (1.0, 0.0), 1.0, 2, 2);

        assert_eq!(out.pixels(), &[255, 0, 255, 0]);
    }

    #[test]
    fn fractional_origin_splits_coverage() {
        let src = mask(2, &[&[255, 0]]);

        let out = resample(src.pixels(), 2, (0.5, 0.0), 1.0, 1, 1);

        assert_eq!(out.pixels(), &[128]);
    }

    #[test]
    fn bilinear_sample_blends_between_pixel_centres() {
        let src = mask(2, &[&[0, 255]]);

        assert!((src.sample(1.0, 0.5) - 0.5).abs() < 1e-6);
        assert!((src.sample(1.5, 0.5) - 1.0).abs() < 1e-6);
        assert!(src.sample(-3.0, 0.5).abs() < 1e-6);
    }

    #[test]
    fn disk_grows_a_point_roundly_inside_the_region_only() {
        let mut src = Mask::new(9, 9);
        src.set(4, 4, 255);
        let mut out = Mask::new(9, 9);

        let region = Region {
            left: 0,
            top: 0,
            right: 9,
            bottom: 5,
        };

        Disk::new(2.0).dilate(&src, region, &mut out);

        assert_eq!(out.get(4, 4), 255);
        assert_eq!(out.get(5, 4), 255, "well inside the radius");
        assert_eq!(out.get(6, 4), 128, "on the radius: half");
        assert!(
            out.get(6, 2) < out.get(6, 4),
            "corners are cut, unlike a square"
        );

        assert_eq!(out.get(7, 4), 0, "beyond the radius");
        assert_eq!(out.get(4, 5), 0, "row 5 is outside the region");
    }

    #[test]
    fn disk_reach_covers_its_soft_edge() {
        assert_eq!(Disk::new(1.0).reach(), 1);
        assert_eq!(Disk::new(2.0).reach(), 2);
        assert_eq!(Disk::new(1.6).reach(), 2);
    }

    #[test]
    fn expand_stays_inside_the_image() {
        let region = Region {
            left: 1,
            top: 0,
            right: 5,
            bottom: 3,
        };

        let grown = region.expand(2, 6, 4);

        assert_eq!(
            grown,
            Region {
                left: 0,
                top: 0,
                right: 6,
                bottom: 4
            }
        );
    }
}
