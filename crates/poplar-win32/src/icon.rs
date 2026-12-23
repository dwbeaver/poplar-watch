//! Icons made from pixels.

use windows::Win32::Foundation::TRUE;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

use crate::{os, Error};

/// An icon, destroyed on drop.
#[derive(Debug)]
pub(super) struct Icon(HICON);

impl Icon {
    /// Makes an icon of a square image: `0xAARRGGBB` words, top row first, with straight
    /// alpha. Windows multiplies the colours by the alpha itself when it draws the icon, so
    /// premultiplied pixels would come out too dark.
    pub(super) fn new(pixels: &[u32]) -> Result<Self, Error> {
        // Windows takes the shape from the alpha channel and ignores the mask, but an icon
        // cannot be made without one.
        let clear = vec![0; pixels.len()];

        let colour = GdiBitmap::new(pixels, Depth::Colour)?;
        let mask = GdiBitmap::new(&clear, Depth::Mask)?;

        let parts = ICONINFO {
            fIcon: TRUE,
            hbmMask: mask.0,
            hbmColor: colour.0,
            ..Default::default()
        };

        // SAFETY: `parts` is a local that is only read, and both bitmaps are alive until after
        // the call. The icon gets copies of them and is owned by the new value.
        let icon = unsafe { CreateIconIndirect(&raw const parts) };

        icon.map(Self).map_err(os("CreateIconIndirect"))
    }

    /// The handle, valid as long as `self`.
    pub(super) fn handle(&self) -> HICON {
        self.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon was created by `Icon::new`, so it is ours to destroy, and it is
        // destroyed exactly once, here.
        let destroyed = unsafe { DestroyIcon(self.0) };

        // Only an invalid handle makes this fail, which ownership rules out.
        debug_assert!(destroyed.is_ok(), "DestroyIcon failed");
    }
}

/// What the pixels of a bitmap are.
#[derive(Debug, Clone, Copy)]
enum Depth {
    /// One bit each.
    Mask,
    /// 32-bit colour with alpha.
    Colour,
}

impl Depth {
    fn bits_per_pixel(self) -> u32 {
        match self {
            Self::Mask => 1,
            Self::Colour => 32,
        }
    }
}

/// A square GDI bitmap, deleted on drop. Never selected into a DC.
#[derive(Debug)]
struct GdiBitmap(HBITMAP);

impl GdiBitmap {
    /// Copies a bitmap out of `words`, which holds one word per pixel of the square whatever
    /// the depth; a mask uses only the first bits of it.
    fn new(words: &[u32], depth: Depth) -> Result<Self, Error> {
        let side = i32::try_from(words.len().isqrt()).map_err(|source| Error::Oversized {
            call: "CreateBitmap",
            source,
        })?;

        // SAFETY: the call copies `side` rows out of `words`, each `side` pixels of at most 32
        // bits, padded to 16 bits. That is at most `side * side` words, and `isqrt` rounds
        // down, so the slice holds them.
        let bitmap = unsafe {
            CreateBitmap(
                side,
                side,
                1,
                depth.bits_per_pixel(),
                Some(words.as_ptr().cast()),
            )
        };

        if bitmap.is_invalid() {
            return Err(Error::NoObject {
                call: "CreateBitmap",
            });
        }

        Ok(Self(bitmap))
    }
}

impl Drop for GdiBitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap was created by `GdiBitmap::new`, is selected nowhere, and is
        // deleted exactly once, here.
        let deleted = unsafe { DeleteObject(self.0) };

        debug_assert!(deleted.as_bool(), "DeleteObject failed");
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Gdi::HBRUSH;
    use windows::Win32::UI::WindowsAndMessaging::{DrawIconEx, DI_NORMAL};

    use super::*;
    use crate::surface::Surface;

    const SIDE: usize = 16;

    /// The red, green and blue of the top-left pixel after drawing an icon of `pixels` on
    /// opaque blue.
    fn drawn_over_blue(pixels: &[u32; SIDE * SIDE]) -> Result<[u8; 3], Error> {
        let icon = Icon::new(pixels)?;
        let mut surface = Surface::new(SIDE, SIDE, 1.0)?;
        surface.pixels_mut()?.fill(0xFF00_00FF);

        // SAFETY: the DC and the icon belong to locals that outlive the call. Sizes of 0 mean
        // the icon's own, and without a brush it is drawn straight over the DC's pixels.
        unsafe {
            DrawIconEx(
                surface.dc(),
                0,
                0,
                icon.handle(),
                0,
                0,
                0,
                HBRUSH::default(),
                DI_NORMAL,
            )
        }
        .map_err(os("DrawIconEx"))?;

        let [_, red, green, blue] = surface.pixels_mut()?[0].to_be_bytes();

        Ok([red, green, blue])
    }

    #[test]
    fn icons_take_straight_alpha() -> Result<(), Error> {
        // White at half alpha. Taken as premultiplied, it would cover the blue completely.
        let [red, green, blue] = drawn_over_blue(&[0x80FF_FFFF; SIDE * SIDE])?;

        assert!(
            red.abs_diff(128) <= 1 && green.abs_diff(128) <= 1 && blue >= 254,
            "{red} {green} {blue}"
        );

        Ok(())
    }

    #[test]
    fn clear_pixels_leave_the_background_alone_whatever_the_mask_says() -> Result<(), Error> {
        let mut pixels = [0; SIDE * SIDE];
        // An icon with no visible pixel at all counts as having no alpha channel.
        pixels[SIDE * SIDE - 1] = 0xFFFF_FFFF;

        assert_eq!(drawn_over_blue(&pixels)?, [0, 0, 255]);

        Ok(())
    }
}
