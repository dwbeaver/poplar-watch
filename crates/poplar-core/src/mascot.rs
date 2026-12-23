pub mod animation;
pub mod compose;
pub mod icon;
pub mod sprites;
pub mod state;

pub const CELL_DIP: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub ground: f32,
    pub left: f32,
    pub above: f32,
    pub below: f32,
}
