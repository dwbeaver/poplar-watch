use std::path::Path;
use std::ptr::{self, NonNull};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};

use crate::gdiplus::{Bitmap, Graphics};
use crate::{os, struct_size, Error};

const HGDI_ERROR: isize = -1;

#[derive(Debug)]
pub struct Surface {
    graphics: Graphics,
    bitmap: Bitmap,
    dib: DibSection,
    dc: MemoryDc,
    width: usize,
    height: usize,
}

impl Surface {
    pub fn new(width: usize, height: usize, scale: f32) -> Result<Self, Error> {
        let oversized = |source| Error::Oversized {
            call: "CreateDIBSection",
            source,
        };

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: struct_size::<BITMAPINFOHEADER>(),
                biWidth: i32::try_from(width).map_err(oversized)?,
                biHeight: -i32::try_from(height).map_err(oversized)?,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };

        let dc = MemoryDc::new()?;
        let mut bits = ptr::null_mut();

        // SAFETY: `dc` is a live DC owned here; `info` is a local describing a 32-bit DIB and
        // is only read; `bits` is a local out pointer for the pixel memory. No file mapping.
        let bitmap = unsafe {
            CreateDIBSection(
                dc.0,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                HANDLE::default(),
                0,
            )
        }
        .map_err(os("CreateDIBSection"))?;

        let dib = DibSection::select(&dc, bitmap, bits)?;

        // SAFETY: the DIB holds `height` packed rows of `width` 32-bit pixels and outlives the
        // bitmap (field order). Its memory is otherwise touched only through
        // `Surface::pixels_mut`, which needs `&mut self`, so no GDI+ call runs meanwhile.
        let bitmap = unsafe { Bitmap::over_pixels(width, height, dib.bits) }?;
        let graphics = Graphics::for_bitmap(&bitmap, scale)?;

        Ok(Self {
            graphics,
            bitmap,
            dib,
            dc,
            width,
            height,
        })
    }

    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    pub fn graphics(&mut self) -> &mut Graphics {
        &mut self.graphics
    }

    pub fn pixels_mut(&mut self) -> Result<&mut [u32], Error> {
        self.graphics.flush()?;

        // SAFETY: `bits` points at `width * height` initialised `u32`s owned by the DIB, which
        // lives as long as `self`. The exclusive borrow of `self` keeps GDI+ from drawing into
        // them while the slice exists.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.dib.bits.as_ptr(), self.width * self.height)
        };

        Ok(pixels)
    }

    pub fn save_png(&mut self, path: &Path) -> Result<(), Error> {
        self.graphics.flush()?;
        self.bitmap.save_png(path)
    }

    pub(super) fn dc(&self) -> HDC {
        self.dc.0
    }
}

#[derive(Debug)]
struct MemoryDc(HDC);

impl MemoryDc {
    fn new() -> Result<Self, Error> {
        // SAFETY: takes no pointers; a null reference DC is documented to mean the screen,
        // and the returned DC is owned by the new value.
        let dc = unsafe { CreateCompatibleDC(None) };

        if dc.is_invalid() {
            return Err(Error::last_os("CreateCompatibleDC"));
        }

        Ok(Self(dc))
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: the DC was created by `MemoryDc::new`, nothing is selected into it any more
        // (the surface drops the DIB first), and it is deleted exactly once, here.
        let deleted = unsafe { DeleteDC(self.0) };

        debug_assert!(deleted.as_bool(), "DeleteDC failed");
    }
}

#[derive(Debug)]
struct DibSection {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: NonNull<u32>,
}

impl DibSection {
    fn select(dc: &MemoryDc, bitmap: HBITMAP, bits: *mut std::ffi::c_void) -> Result<Self, Error> {
        let Some(bits) = NonNull::new(bits.cast::<u32>()) else {
            delete_bitmap(bitmap);

            return Err(Error::NoObject {
                call: "CreateDIBSection",
            });
        };

        // SAFETY: the DC and the bitmap are live handles owned by the caller, and a DIB section
        // may be selected into a memory DC.
        let previous = unsafe { SelectObject(dc.0, bitmap) };

        if previous.is_invalid() || previous.0 as isize == HGDI_ERROR {
            delete_bitmap(bitmap);

            return Err(Error::NoObject {
                call: "SelectObject",
            });
        }

        Ok(Self {
            dc: dc.0,
            bitmap,
            previous,
            bits,
        })
    }
}

impl Drop for DibSection {
    fn drop(&mut self) {
        // SAFETY: `previous` is the object the DC held before `select`, and the DC is still
        // alive because the surface drops it after this.
        let restored = unsafe { SelectObject(self.dc, self.previous) };

        debug_assert!(!restored.is_invalid(), "SelectObject failed to restore");

        delete_bitmap(self.bitmap);
    }
}

fn delete_bitmap(bitmap: HBITMAP) {
    // SAFETY: callers pass a bitmap they own, created by CreateDIBSection and no longer
    // selected anywhere, and never use it again.
    let deleted = unsafe { DeleteObject(bitmap) };

    debug_assert!(deleted.as_bool(), "DeleteObject failed");
}
