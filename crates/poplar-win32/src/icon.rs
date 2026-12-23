use windows::Win32::Foundation::TRUE;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

use crate::{os, Error};

#[derive(Debug)]
pub(super) struct Icon(HICON);

impl Icon {
    pub(super) fn new(pixels: &[u32]) -> Result<Self, Error> {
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

    pub(super) fn handle(&self) -> HICON {
        self.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon was created by `Icon::new`, so it is ours to destroy, and it is
        // destroyed exactly once, here.
        let destroyed = unsafe { DestroyIcon(self.0) };

        debug_assert!(destroyed.is_ok(), "DestroyIcon failed");
    }
}

#[derive(Debug, Clone, Copy)]
enum Depth {
    Mask,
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

#[derive(Debug)]
struct GdiBitmap(HBITMAP);

impl GdiBitmap {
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
        pixels[SIDE * SIDE - 1] = 0xFFFF_FFFF;

        assert_eq!(drawn_over_blue(&pixels)?, [0, 0, 255]);

        Ok(())
    }
}
