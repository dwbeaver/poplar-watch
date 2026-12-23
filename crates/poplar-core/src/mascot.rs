//! The beaver mascot.
//!
//! A state machine driven by CPU samples and the clock (`state`), the timing rules of its
//! animation (`animation`), its pre-drawn frames (`sprites`), how one frame is put on the
//! canvas (`compose`), and its small version for the notification area (`icon`). None of it
//! touches Windows.

pub mod animation;
pub mod compose;
pub mod icon;
pub mod sprites;
pub mod state;

/// Side of the mascot's square cell, `S`, in DIPs. Every mascot measurement is a fraction
/// of it, so changing it resizes the mascot and the room the layout reserves for it.
pub const CELL_DIP: f32 = 80.0;

/// Where the mascot stands in its cell and how far its drawing reaches, in cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    /// The ground line, below the top of the cell.
    pub ground: f32,
    /// Beyond the cell's left edge (the resting branch sticks out there).
    pub left: f32,
    /// Above the ground line (the sitting head, or the highest sleep letter).
    pub above: f32,
    /// Below the ground line.
    pub below: f32,
}
