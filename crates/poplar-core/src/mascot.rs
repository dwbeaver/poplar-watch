//! The beaver mascot.
//!
//! A state machine driven by CPU samples and the clock (`state`), the timing and placement
//! rules of its animation (`animation`), its sprites (`sprites`), and how one frame is
//! composited from them (`compose`). None of it touches Windows.

pub mod animation;
pub mod compose;
pub mod sprites;
pub mod state;

/// Side of the mascot's square cell, `S`, in DIPs. Every mascot measurement is a fraction
/// of it, so changing it resizes the mascot and the room the layout reserves for it.
pub const CELL_DIP: f32 = 80.0;

/// How far the mascot's drawing reaches, in cells, measured from the left edge of its cell
/// and from the ground line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    /// Beyond the cell's left edge (the resting branch sticks out there).
    pub left: f32,
    /// Above the ground line (the sitting head, or the highest sleep letter).
    pub above: f32,
    /// Below the ground line.
    pub below: f32,
}
