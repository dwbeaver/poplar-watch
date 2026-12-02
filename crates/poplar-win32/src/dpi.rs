//! Per-monitor DPI awareness, and the scale factor that follows from a DPI value.

use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

use crate::{os, Error};

/// DPI at 100% scaling.
const BASE_DPI: u16 = 96;

/// Opts into per-monitor v2 awareness, so the window gets physical pixels and a
/// `WM_DPICHANGED` instead of being bitmap-stretched by the system.
///
/// # Errors
///
/// Returns the [`Error`] of the Win32 call that failed.
pub fn enable_per_monitor_awareness() -> Result<(), Error> {
    // SAFETY: no pointers; fails harmlessly if awareness was already set.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .map_err(os("SetProcessDpiAwarenessContext"))
}

/// Pixels per DIP for a DPI value. Values below 96 (including 0, which `GetDpiForWindow`
/// returns for an invalid window) count as 100%.
pub(crate) fn scale_for_dpi(dpi: u32) -> f32 {
    let dpi = u16::try_from(dpi).unwrap_or(u16::MAX).max(BASE_DPI);

    f32::from(dpi) / f32::from(BASE_DPI)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_dpis_give_their_scaling_percentages() {
        assert!((scale_for_dpi(144) - 1.5).abs() < f32::EPSILON);
        assert!((scale_for_dpi(192) - 2.0).abs() < f32::EPSILON);
    }

    #[test]
    fn zero_or_low_dpi_counts_as_one() {
        assert!((scale_for_dpi(0) - 1.0).abs() < f32::EPSILON);
        assert!((scale_for_dpi(72) - 1.0).abs() < f32::EPSILON);
    }
}
