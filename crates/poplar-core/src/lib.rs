//! The rules of poplar-watch, with no operating system in sight: settings, how they are
//! parsed and saved, and what the tray menu offers to change, system load arithmetic, the beaver's behaviour and which frame it shows, the
//! widget's layout and the HUD's geometry, how coverage becomes inked pixels, and whether
//! the sign-in start entry points at the running executable.
//!
//! Everything here is plain Rust, so it is tested without Windows.

#![expect(
    clippy::cargo_common_metadata,
    reason = "the project has no public repository yet, and a made-up URL would be worse"
)]

pub mod autostart;
pub mod config;
pub mod hud;
pub mod layout;
pub mod mascot;
pub mod metrics;
pub mod product;
pub mod raster;
pub mod settings;
pub mod theme;
