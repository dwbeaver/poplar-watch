//! The rules of poplar-watch, with no operating system in sight: settings and how they are
//! parsed, system load arithmetic, the beaver's behaviour and how its frames are composited,
//! the widget's layout, and how coverage becomes inked pixels.
//!
//! Everything here is plain Rust, so it is tested without Windows.

#![expect(
    clippy::cargo_common_metadata,
    reason = "the project has no public repository yet, and a made-up URL would be worse"
)]

pub mod config;
pub mod layout;
pub mod mascot;
pub mod metrics;
pub mod raster;
pub mod theme;
