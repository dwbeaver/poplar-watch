//! Everything that talks to Windows. All `unsafe` in the workspace lives in this crate; the
//! rest of the program sees safe functions and owning types that release in `Drop`.

#![expect(
    clippy::cargo_common_metadata,
    reason = "the project has no public repository yet, and a made-up URL would be worse"
)]

pub mod autostart;
pub mod counters;
pub mod dpi;
pub mod gdiplus;
mod icon;
pub mod process;
pub mod surface;
pub mod tray;
pub mod window;

use std::fmt;

/// A failed platform call.
#[derive(Debug)]
pub enum Error {
    /// A Win32 call failed.
    Os {
        call: &'static str,
        source: windows::core::Error,
    },
    /// A GDI+ call returned a status other than `Ok`.
    Gdiplus { call: &'static str, status: i32 },
    /// A GDI+ create call reported success but returned no object.
    NoObject { call: &'static str },
    /// A size does not fit the integer type a call takes.
    Oversized {
        call: &'static str,
        source: std::num::TryFromIntError,
    },
    /// A value being drawn as text failed to format.
    Format,
    /// The window was destroyed, so its handle must no longer be used.
    WindowGone,
}

impl Error {
    /// The failure of a Win32 call that reports errors through `GetLastError`.
    fn last_os(call: &'static str) -> Self {
        Self::Os {
            call,
            source: windows::core::Error::from_win32(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os { call, source } => write!(f, "{call} failed: {}", source.message()),
            Self::Gdiplus { call, status } => write!(f, "{call} failed with GDI+ status {status}"),
            Self::NoObject { call } => write!(f, "{call} returned no object"),
            Self::Oversized { call, source } => write!(f, "{call}: size out of range ({source})"),
            Self::Format => f.write_str("formatting text to draw failed"),
            Self::WindowGone => f.write_str("the widget window no longer exists"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Os { source, .. } => Some(source),
            Self::Oversized { source, .. } => Some(source),
            Self::Gdiplus { .. } | Self::NoObject { .. } | Self::Format | Self::WindowGone => None,
        }
    }
}

/// Wraps a `windows` crate error with the name of the call that produced it, for `map_err`.
fn os(call: &'static str) -> impl FnOnce(windows::core::Error) -> Error {
    move |source| Error::Os { call, source }
}

/// `cbSize` of a Win32 structure.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Win32 structures with a size field are a few hundred bytes"
)]
fn struct_size<T>() -> u32 {
    std::mem::size_of::<T>() as u32
}
