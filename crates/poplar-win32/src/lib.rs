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

#[derive(Debug)]
pub enum Error {
    Os {
        call: &'static str,
        source: windows::core::Error,
    },
    Gdiplus {
        call: &'static str,
        status: i32,
    },
    NoObject {
        call: &'static str,
    },
    Oversized {
        call: &'static str,
        source: std::num::TryFromIntError,
    },
    Format,
    WindowGone,
}

impl Error {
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

fn os(call: &'static str) -> impl FnOnce(windows::core::Error) -> Error {
    move |source| Error::Os { call, source }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Win32 structures with a size field are a few hundred bytes"
)]
fn struct_size<T>() -> u32 {
    std::mem::size_of::<T>() as u32
}
