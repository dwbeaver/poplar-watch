use std::fmt::{self, Write as _};
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::OnceLock;

use windows::core::{w, GUID, HSTRING, PCWSTR};
use windows::Win32::Graphics::GdiPlus::{
    CombineModeReplace, FillModeAlternate, FlushIntentionSync, FontStyle, FontStyleBold,
    FontStyleRegular, GdipCloneStringFormat, GdipCreateBitmapFromScan0, GdipCreateFont,
    GdipCreateFontFamilyFromName, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePen,
    GdipDeleteStringFormat, GdipDisposeImage, GdipDrawArc, GdipDrawBezier, GdipDrawEllipse,
    GdipDrawLines, GdipDrawPolygon, GdipDrawString, GdipFillEllipse, GdipFillPolygon,
    GdipFillRectangle, GdipFlush, GdipGetCellAscent, GdipGetEmHeight, GdipGetImageGraphicsContext,
    GdipMeasureString, GdipResetClip, GdipResetWorldTransform, GdipSaveImageToFile,
    GdipScaleWorldTransform, GdipSetClipRect, GdipSetPenEndCap, GdipSetPenLineJoin,
    GdipSetPenStartCap, GdipSetSmoothingMode, GdipSetSolidFillColor, GdipSetStringFormatFlags,
    GdipSetTextRenderingHint, GdipStringFormatGetGenericTypographic, GdipTranslateWorldTransform,
    GdiplusStartup, GdiplusStartupInput, GpBitmap, GpFont, GpFontFamily, GpGraphics, GpImage,
    GpPen, GpSolidFill, GpStringFormat, LineCapRound, LineJoinRound, MatrixOrderAppend,
    MatrixOrderPrepend, PointF, RectF, SmoothingModeAntiAlias, Status, StringFormatFlagsNoClip,
    StringFormatFlagsNoWrap, TextRenderingHintAntiAlias, UnitPixel, UnitWorld,
};

use crate::Error;

const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;

const PNG_ENCODER: GUID = GUID::from_u128(0x557c_f406_1a04_11d3_9a73_0000_f81e_f32e);

const MAX_TEXT: usize = 64;

const MAX_POINTS: usize = 64;

const TEXT_BOX: f32 = 1000.0;

fn check(call: &'static str, status: Status) -> Result<(), Error> {
    if status.0 == 0 {
        Ok(())
    } else {
        Err(Error::Gdiplus {
            call,
            status: status.0,
        })
    }
}

fn created<T>(call: &'static str, raw: *mut T) -> Result<NonNull<T>, Error> {
    NonNull::new(raw).ok_or(Error::NoObject { call })
}

fn start() -> Result<(), Error> {
    static SESSION: OnceLock<Result<usize, i32>> = OnceLock::new();

    let session = SESSION.get_or_init(|| {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };

        let mut token = 0;

        // SAFETY: `token` and `input` are valid for the call. The output pointer may be null
        // because the background thread is not suppressed.
        let status = unsafe { GdiplusStartup(&raw mut token, &raw const input, ptr::null_mut()) };

        if status.0 == 0 {
            Ok(token)
        } else {
            Err(status.0)
        }
    });

    match session {
        Ok(_) => Ok(()),
        Err(status) => Err(Error::Gdiplus {
            call: "GdiplusStartup",
            status: *status,
        }),
    }
}

fn white(opacity: f32) -> u32 {
    let alpha = u32::from(poplar_core::raster::unit_to_byte(opacity));

    alpha << 24 | 0x00FF_FFFF
}

#[derive(Debug)]
pub(super) struct Bitmap(NonNull<GpBitmap>);

impl Bitmap {
    pub(super) unsafe fn over_pixels(
        width: usize,
        height: usize,
        pixels: NonNull<u32>,
    ) -> Result<Self, Error> {
        const CALL: &str = "GdipCreateBitmapFromScan0";

        start()?;

        let oversized = |source| Error::Oversized { call: CALL, source };
        let stride = i32::try_from(width.saturating_mul(4)).map_err(oversized)?;
        let width = i32::try_from(width).map_err(oversized)?;
        let height = i32::try_from(height).map_err(oversized)?;
        let mut raw = ptr::null_mut();

        // SAFETY: the caller guarantees the pixel memory for the bitmap's life; `raw` is a
        // local out pointer that receives a new bitmap this function takes ownership of.
        let status = unsafe {
            GdipCreateBitmapFromScan0(
                width,
                height,
                stride,
                PIXEL_FORMAT_32BPP_PARGB,
                Some(pixels.as_ptr().cast_const().cast()),
                &raw mut raw,
            )
        };

        check(CALL, status)?;

        created(CALL, raw).map(Self)
    }

    fn as_image(&self) -> *mut GpImage {
        self.0.as_ptr().cast()
    }

    pub(super) fn save_png(&self, path: &Path) -> Result<(), Error> {
        let path = HSTRING::from(path.as_os_str());

        // SAFETY: `self` owns a live image; `path` and `PNG_ENCODER` outlive the call and are
        // only read; a null parameter list is allowed because the PNG encoder takes none.
        let status =
            unsafe { GdipSaveImageToFile(self.as_image(), &path, &PNG_ENCODER, ptr::null()) };

        check("GdipSaveImageToFile", status)
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the bitmap was created by GDI+ and is disposed exactly once, here.
        let status = unsafe { GdipDisposeImage(self.as_image()) };

        debug_assert_eq!(status.0, 0, "GdipDisposeImage");
    }
}

#[derive(Debug)]
pub struct Graphics {
    raw: NonNull<GpGraphics>,
    scale: f32,
    format: StringFormat,
    points: [PointF; MAX_POINTS],
}

impl Graphics {
    pub(super) fn for_bitmap(bitmap: &Bitmap, scale: f32) -> Result<Self, Error> {
        let format = StringFormat::new()?;
        let mut raw = ptr::null_mut();

        // SAFETY: `bitmap` owns a live image, borrowed for the call; `raw` is a local out
        // pointer that receives a new graphics object this function takes ownership of.
        let status = unsafe { GdipGetImageGraphicsContext(bitmap.as_image(), &raw mut raw) };
        check("GdipGetImageGraphicsContext", status)?;

        let graphics = Self {
            raw: created("GdipGetImageGraphicsContext", raw)?,
            scale,
            format,
            points: [PointF::default(); MAX_POINTS],
        };

        // SAFETY: `graphics.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetSmoothingMode(graphics.raw.as_ptr(), SmoothingModeAntiAlias) };
        check("GdipSetSmoothingMode", status)?;

        // SAFETY: `graphics.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status =
            unsafe { GdipSetTextRenderingHint(graphics.raw.as_ptr(), TextRenderingHintAntiAlias) };
        check("GdipSetTextRenderingHint", status)?;

        graphics.reset_transform()?;

        Ok(graphics)
    }

    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub(super) fn flush(&mut self) -> Result<(), Error> {
        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipFlush(self.raw.as_ptr(), FlushIntentionSync) };

        check("GdipFlush", status)
    }

    fn reset_transform(&self) -> Result<(), Error> {
        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipResetWorldTransform(self.raw.as_ptr()) };
        check("GdipResetWorldTransform", status)?;

        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe {
            GdipScaleWorldTransform(self.raw.as_ptr(), self.scale, self.scale, MatrixOrderAppend)
        };

        check("GdipScaleWorldTransform", status)
    }

    pub fn text(
        &mut self,
        font: &Font,
        brush: &SolidBrush,
        (x, baseline): (f32, f32),
        text: fmt::Arguments<'_>,
    ) -> Result<(), Error> {
        let layout = RectF {
            X: x,
            Y: baseline - font.ascent,
            Width: TEXT_BOX,
            Height: TEXT_BOX,
        };

        let mut line = Utf16Line::default();
        line.write_fmt(text).map_err(|fmt::Error| Error::Format)?;

        // SAFETY: the graphics, font, format and brush are non-null objects owned by their
        // values and freed only in `Drop`; `layout` is a local; `line` holds `len` UTF-16 units
        // and GDI+ reads exactly `len` of them, so no terminator is needed.
        let status = unsafe {
            GdipDrawString(
                self.raw.as_ptr(),
                PCWSTR(line.units.as_ptr()),
                line.len(),
                font.raw.as_ptr(),
                &raw const layout,
                self.format.raw.as_ptr(),
                brush.raw.as_ptr().cast(),
            )
        };

        check("GdipDrawString", status)
    }

    pub fn measure(&mut self, font: &Font, text: fmt::Arguments<'_>) -> Result<f32, Error> {
        let mut line = Utf16Line::default();
        line.write_fmt(text).map_err(|fmt::Error| Error::Format)?;

        let layout = RectF {
            X: 0.0,
            Y: 0.0,
            Width: TEXT_BOX,
            Height: TEXT_BOX,
        };

        let mut bounds = RectF::default();

        // SAFETY: the graphics, font and format are non-null objects owned by their values and
        // freed only in `Drop`; `line` holds `len` UTF-16 units and GDI+ reads exactly that
        // many; `layout` is only read and `bounds` is a local out value. The two optional
        // counts may be null.
        let status = unsafe {
            GdipMeasureString(
                self.raw.as_ptr(),
                PCWSTR(line.units.as_ptr()),
                line.len(),
                font.raw.as_ptr(),
                &raw const layout,
                self.format.raw.as_ptr(),
                &raw mut bounds,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };

        check("GdipMeasureString", status)?;

        Ok(bounds.Width)
    }

    pub fn zoomed(
        &mut self,
        (x, y): (f32, f32),
        zoom: f32,
        draw: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status =
            unsafe { GdipTranslateWorldTransform(self.raw.as_ptr(), x, y, MatrixOrderPrepend) };
        check("GdipTranslateWorldTransform", status)?;

        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status =
            unsafe { GdipScaleWorldTransform(self.raw.as_ptr(), zoom, zoom, MatrixOrderPrepend) };
        check("GdipScaleWorldTransform", status)?;

        let drawn = draw(self);
        self.reset_transform()?;

        drawn
    }

    pub fn clipped(
        &mut self,
        (x, y): (f32, f32),
        (width, height): (f32, f32),
        draw: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status =
            unsafe { GdipSetClipRect(self.raw.as_ptr(), x, y, width, height, CombineModeReplace) };
        check("GdipSetClipRect", status)?;

        let drawn = draw(self);

        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it only.
        let status = unsafe { GdipResetClip(self.raw.as_ptr()) };
        check("GdipResetClip", status)?;

        drawn
    }

    fn load_points(&mut self, points: impl IntoIterator<Item = (f32, f32)>) -> i32 {
        let mut count = 0;

        for (slot, (x, y)) in self.points.iter_mut().zip(points) {
            *slot = PointF { X: x, Y: y };
            count += 1;
        }

        count
    }

    pub fn polyline(
        &mut self,
        pen: &Pen,
        points: impl IntoIterator<Item = (f32, f32)>,
    ) -> Result<(), Error> {
        let count = self.load_points(points);

        // SAFETY: `self.raw` and `pen.raw` are non-null objects owned by their values and freed
        // only in `Drop`; `self.points` is an initialised array and GDI+ reads its first `count`.
        let status = unsafe {
            GdipDrawLines(
                self.raw.as_ptr(),
                pen.raw.as_ptr(),
                self.points.as_ptr(),
                count,
            )
        };

        check("GdipDrawLines", status)
    }

    pub fn polygon(
        &mut self,
        pen: &Pen,
        points: impl IntoIterator<Item = (f32, f32)>,
    ) -> Result<(), Error> {
        let count = self.load_points(points);

        // SAFETY: `self.raw` and `pen.raw` are non-null objects owned by their values and freed
        // only in `Drop`; `self.points` is an initialised array and GDI+ reads its first `count`.
        let status = unsafe {
            GdipDrawPolygon(
                self.raw.as_ptr(),
                pen.raw.as_ptr(),
                self.points.as_ptr(),
                count,
            )
        };

        check("GdipDrawPolygon", status)
    }

    pub fn fill_polygon(
        &mut self,
        brush: &SolidBrush,
        points: impl IntoIterator<Item = (f32, f32)>,
    ) -> Result<(), Error> {
        let count = self.load_points(points);

        // SAFETY: `self.raw` and `brush.raw` are non-null objects owned by their values and
        // freed only in `Drop`; `self.points` is an initialised array and GDI+ reads its first
        // `count`.
        let status = unsafe {
            GdipFillPolygon(
                self.raw.as_ptr(),
                brush.raw.as_ptr().cast(),
                self.points.as_ptr(),
                count,
                FillModeAlternate,
            )
        };

        check("GdipFillPolygon", status)
    }

    pub fn arc(
        &mut self,
        pen: &Pen,
        (x, y): (f32, f32),
        radius: f32,
        (start, sweep): (f32, f32),
    ) -> Result<(), Error> {
        let side = 2.0 * radius;

        // SAFETY: `self.raw` and `pen.raw` are non-null objects owned by their values and freed
        // only in `Drop`; the rest are plain values.
        let status = unsafe {
            GdipDrawArc(
                self.raw.as_ptr(),
                pen.raw.as_ptr(),
                x - radius,
                y - radius,
                side,
                side,
                start,
                sweep,
            )
        };

        check("GdipDrawArc", status)
    }

    pub fn circle(&mut self, pen: &Pen, (x, y): (f32, f32), radius: f32) -> Result<(), Error> {
        let side = 2.0 * radius;

        // SAFETY: `self.raw` and `pen.raw` are non-null objects owned by their values and freed
        // only in `Drop`; the rest are plain values.
        let status = unsafe {
            GdipDrawEllipse(
                self.raw.as_ptr(),
                pen.raw.as_ptr(),
                x - radius,
                y - radius,
                side,
                side,
            )
        };

        check("GdipDrawEllipse", status)
    }

    pub fn fill_circle(
        &mut self,
        brush: &SolidBrush,
        (x, y): (f32, f32),
        radius: f32,
    ) -> Result<(), Error> {
        let side = 2.0 * radius;

        // SAFETY: `self.raw` and `brush.raw` are non-null objects owned by their values and
        // freed only in `Drop`; the rest are plain values.
        let status = unsafe {
            GdipFillEllipse(
                self.raw.as_ptr(),
                brush.raw.as_ptr().cast(),
                x - radius,
                y - radius,
                side,
                side,
            )
        };

        check("GdipFillEllipse", status)
    }

    pub fn bezier(&mut self, pen: &Pen, points: [(f32, f32); 4]) -> Result<(), Error> {
        let [(x1, y1), (x2, y2), (x3, y3), (x4, y4)] = points;

        // SAFETY: `self.raw` and `pen.raw` are non-null objects owned by their values and freed
        // only in `Drop`; the rest are plain values.
        let status = unsafe {
            GdipDrawBezier(
                self.raw.as_ptr(),
                pen.raw.as_ptr(),
                x1,
                y1,
                x2,
                y2,
                x3,
                y3,
                x4,
                y4,
            )
        };

        check("GdipDrawBezier", status)
    }

    pub fn fill_rect(
        &mut self,
        brush: &SolidBrush,
        (x, y): (f32, f32),
        (width, height): (f32, f32),
    ) -> Result<(), Error> {
        // SAFETY: `self.raw` and `brush.raw` are non-null objects owned by their values and
        // freed only in `Drop`; the rest are plain values.
        let status = unsafe {
            GdipFillRectangle(
                self.raw.as_ptr(),
                brush.raw.as_ptr().cast(),
                x,
                y,
                width,
                height,
            )
        };

        check("GdipFillRectangle", status)
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        // SAFETY: created by GDI+ and deleted exactly once, here.
        let status = unsafe { GdipDeleteGraphics(self.raw.as_ptr()) };

        debug_assert_eq!(status.0, 0, "GdipDeleteGraphics");
    }
}

struct Utf16Line {
    units: [u16; MAX_TEXT],
    len: usize,
}

impl Default for Utf16Line {
    fn default() -> Self {
        Self {
            units: [0; MAX_TEXT],
            len: 0,
        }
    }
}

impl Utf16Line {
    fn len(&self) -> i32 {
        i32::try_from(self.len).unwrap_or(0)
    }
}

impl fmt::Write for Utf16Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for unit in s.encode_utf16() {
            let Some(slot) = self.units.get_mut(self.len) else {
                break;
            };

            *slot = unit;
            self.len += 1;
        }

        Ok(())
    }
}

#[derive(Debug)]
struct StringFormat {
    raw: NonNull<GpStringFormat>,
}

impl StringFormat {
    fn new() -> Result<Self, Error> {
        start()?;

        let mut generic = ptr::null_mut();

        // SAFETY: `generic` is a local out pointer. It receives a format GDI+ itself owns,
        // which is only cloned below and never freed here.
        let status = unsafe { GdipStringFormatGetGenericTypographic(&raw mut generic) };
        check("GdipStringFormatGetGenericTypographic", status)?;

        let mut raw = ptr::null_mut();

        // SAFETY: `generic` was just returned by GDI+ and stays valid for the process; `raw` is
        // a local out pointer that receives a clone this function takes ownership of.
        let status = unsafe { GdipCloneStringFormat(generic, &raw mut raw) };
        check("GdipCloneStringFormat", status)?;

        let format = Self {
            raw: created("GdipCloneStringFormat", raw)?,
        };

        let flags = StringFormatFlagsNoWrap.0 | StringFormatFlagsNoClip.0;

        // SAFETY: `format.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetStringFormatFlags(format.raw.as_ptr(), flags) };
        check("GdipSetStringFormatFlags", status)?;

        Ok(format)
    }
}

impl Drop for StringFormat {
    fn drop(&mut self) {
        // SAFETY: a clone this value owns, deleted exactly once, here.
        let status = unsafe { GdipDeleteStringFormat(self.raw.as_ptr()) };

        debug_assert_eq!(status.0, 0, "GdipDeleteStringFormat");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Semibold,
    Bold,
}

#[derive(Debug)]
struct FontFamily {
    raw: NonNull<GpFontFamily>,
}

impl FontFamily {
    fn named(name: PCWSTR) -> Result<Self, Error> {
        start()?;

        let mut raw = ptr::null_mut();

        // SAFETY: `name` is a static NUL-terminated string; a null collection means the
        // installed fonts; `raw` is a valid out pointer.
        let status = unsafe { GdipCreateFontFamilyFromName(name, ptr::null_mut(), &raw mut raw) };
        check("GdipCreateFontFamilyFromName", status)?;

        created("GdipCreateFontFamilyFromName", raw).map(|raw| Self { raw })
    }
}

impl Drop for FontFamily {
    fn drop(&mut self) {
        // SAFETY: created by GDI+ and deleted exactly once, here.
        let status = unsafe { GdipDeleteFontFamily(self.raw.as_ptr()) };

        debug_assert_eq!(status.0, 0, "GdipDeleteFontFamily");
    }
}

#[derive(Debug)]
pub struct Font {
    raw: NonNull<GpFont>,
    ascent: f32,
    _family: FontFamily,
}

impl Font {
    pub fn new(face: Face, em: f32) -> Result<Self, Error> {
        let (family, style): (FontFamily, FontStyle) = match face {
            Face::Semibold => (
                FontFamily::named(w!("Segoe UI Semibold"))?,
                FontStyleRegular,
            ),
            Face::Bold => (FontFamily::named(w!("Segoe UI"))?, FontStyleBold),
        };

        let mut cell_ascent = 0;
        let mut em_height = 0;

        // SAFETY: `family.raw` is a non-null family owned by `family`, alive until it drops
        // below; `cell_ascent` is a local out pointer.
        let status =
            unsafe { GdipGetCellAscent(family.raw.as_ptr(), style.0, &raw mut cell_ascent) };
        check("GdipGetCellAscent", status)?;

        // SAFETY: `family.raw` is a non-null family owned by `family`, alive until it drops
        // below; `em_height` is a local out pointer.
        let status = unsafe { GdipGetEmHeight(family.raw.as_ptr(), style.0, &raw mut em_height) };
        check("GdipGetEmHeight", status)?;

        let mut raw = ptr::null_mut();

        // SAFETY: `family.raw` is a non-null family owned by `family`; `raw` is a local out
        // pointer that receives a new font this function takes ownership of.
        let status =
            unsafe { GdipCreateFont(family.raw.as_ptr(), em, style.0, UnitPixel, &raw mut raw) };
        check("GdipCreateFont", status)?;

        Ok(Self {
            raw: created("GdipCreateFont", raw)?,
            ascent: em * f32::from(cell_ascent) / f32::from(em_height.max(1)),
            _family: family,
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: created by GDI+ and deleted exactly once, here, before its family.
        let status = unsafe { GdipDeleteFont(self.raw.as_ptr()) };

        debug_assert_eq!(status.0, 0, "GdipDeleteFont");
    }
}

#[derive(Debug)]
pub struct SolidBrush {
    raw: NonNull<GpSolidFill>,
}

impl SolidBrush {
    pub fn new() -> Result<Self, Error> {
        start()?;

        let mut raw = ptr::null_mut();

        // SAFETY: `raw` is a local out pointer that receives a new object this function takes
        // ownership of; the other arguments are plain values.
        let status = unsafe { GdipCreateSolidFill(white(1.0), &raw mut raw) };
        check("GdipCreateSolidFill", status)?;

        created("GdipCreateSolidFill", raw).map(|raw| Self { raw })
    }

    pub fn set_opacity(&mut self, opacity: f32) -> Result<(), Error> {
        // SAFETY: `self.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetSolidFillColor(self.raw.as_ptr(), white(opacity)) };

        check("GdipSetSolidFillColor", status)
    }
}

impl Drop for SolidBrush {
    fn drop(&mut self) {
        // SAFETY: created by GDI+ and deleted exactly once, here.
        let status = unsafe { GdipDeleteBrush(self.raw.as_ptr().cast()) };

        debug_assert_eq!(status.0, 0, "GdipDeleteBrush");
    }
}

#[derive(Debug)]
pub struct Pen {
    raw: NonNull<GpPen>,
}

impl Pen {
    pub fn new(width: f32) -> Result<Self, Error> {
        start()?;

        let mut raw = ptr::null_mut();

        // SAFETY: `raw` is a local out pointer that receives a new object this function takes
        // ownership of; the other arguments are plain values.
        let status = unsafe { GdipCreatePen1(white(1.0), width, UnitWorld, &raw mut raw) };
        check("GdipCreatePen1", status)?;

        let pen = Self {
            raw: created("GdipCreatePen1", raw)?,
        };

        // SAFETY: `pen.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetPenLineJoin(pen.raw.as_ptr(), LineJoinRound) };
        check("GdipSetPenLineJoin", status)?;

        // SAFETY: `pen.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetPenStartCap(pen.raw.as_ptr(), LineCapRound) };
        check("GdipSetPenStartCap", status)?;

        // SAFETY: `pen.raw` is a non-null GDI+ object this value owns and frees only in `Drop`,
        // so it is alive; the call takes it and plain values only.
        let status = unsafe { GdipSetPenEndCap(pen.raw.as_ptr(), LineCapRound) };
        check("GdipSetPenEndCap", status)?;

        Ok(pen)
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        // SAFETY: created by GDI+ and deleted exactly once, here.
        let status = unsafe { GdipDeletePen(self.raw.as_ptr()) };

        debug_assert_eq!(status.0, 0, "GdipDeletePen");
    }
}
