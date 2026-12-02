//! Timing and placement rules of the mascot animation, as plain functions of CPU load and
//! time. Lengths are in cells (`S`).

use std::f32::consts::PI;
use std::time::Duration;

use super::sprites;
use crate::metrics::Percent;

/// Samples below this load count towards falling asleep.
pub(crate) const CALM_BELOW: f32 = 5.0;

/// Consecutive calm samples before the beaver gets drowsy.
pub(crate) const CALM_SAMPLES: u32 = 5;

/// A sample at or above this load wakes the beaver. Higher than `CALM_BELOW` so load that
/// hovers around the sleep threshold does not wake it every few seconds.
pub(crate) const WAKE_AT: f32 = 8.0;

/// How long each passing phase lasts.
pub(crate) const DROWSY_FOR: Duration = Duration::from_millis(1000);
pub(crate) const SETTLING_FOR: Duration = Duration::from_millis(500);
pub(crate) const WAKING_FOR: Duration = Duration::from_millis(400);

/// One breath while asleep: half breathing in, half out.
const BREATH_SECONDS: f32 = 3.2;

/// Time for one letter to rise from the head and fade.
const LETTER_SECONDS: f32 = 3.6;

/// Frame period while asleep. The letters drift about 7 DIPs a second, so a quarter second
/// keeps steps under 2 DIPs at a quarter of the eating frame rate or less.
pub(crate) const SLEEP_FRAME: Duration = Duration::from_millis(250);

/// Mouth toggles per second at or below `CALM_BELOW`, and at full load.
const SLOWEST_CHEW: f32 = 2.0;
const FASTEST_CHEW: f32 = 10.0;

/// Branch eaten per second, in cells: a base rate plus a share per percent of load.
const BITE_BASE: f32 = 0.0074;
const BITE_PER_PERCENT: f32 = 0.0017;

/// A new branch appears once less than this much of the held one is left, in cells.
const SHORTEST_BRANCH: f32 = 0.28;

/// The sleep letters, in cells, against progress `p` (0.0..1.0) through one rise. Each letter
/// grows from `LETTER_HEIGHT` by `LETTER_GROWTH`; starts `LETTER_LEFT` from the cell's left
/// and drifts `LETTER_DRIFT` right with a wobble of `LETTER_WOBBLE` at `LETTER_WOBBLE_RATE`
/// radians per unit of `p`; and rises `LETTER_RISE` from `LETTER_START_RISE` above a point
/// `LETTER_ORIGIN` of the sleep cell's height below its top (just above the head).
const LETTER_HEIGHT: f32 = 0.075;
const LETTER_GROWTH: f32 = 0.075;
const LETTER_LEFT: f32 = 0.60;
const LETTER_DRIFT: f32 = 0.20;
const LETTER_WOBBLE: f32 = 0.03;
const LETTER_WOBBLE_RATE: f32 = 9.0;
const LETTER_ORIGIN: f32 = 0.30;
const LETTER_START_RISE: f32 = 0.05;
const LETTER_RISE: f32 = 0.34;

/// Progress at which a letter turns from `z` into `Z`.
const LETTER_CAPITAL_FROM: f32 = 0.34;

/// Shapes the fade: below 1 a letter stays near full opacity for longer mid-rise.
const LETTER_FADE_EXPONENT: f32 = 0.8;

/// Visible length of a whole held branch, in cells.
pub(crate) fn branch_length() -> f32 {
    sprites::BRANCH_LENGTH / sprites::BAKED_CELL
}

/// Mouth toggles per second: linear from `SLOWEST_CHEW` at `CALM_BELOW` to `FASTEST_CHEW`
/// at 100%.
pub(crate) fn chew_rate(cpu: Percent) -> f32 {
    let busy = ((cpu.value() - CALM_BELOW) / (100.0 - CALM_BELOW)).clamp(0.0, 1.0);

    SLOWEST_CHEW + (FASTEST_CHEW - SLOWEST_CHEW) * busy
}

/// Fraction of a whole branch eaten per second.
pub(crate) fn bite_speed(cpu: Percent) -> f32 {
    (BITE_BASE + BITE_PER_PERCENT * cpu.value()) / branch_length()
}

/// Whether so little of the branch is left that a fresh one should replace it.
pub(crate) fn branch_spent(eaten: f32) -> bool {
    (1.0 - eaten) * branch_length() < SHORTEST_BRANCH
}

/// Whether the sleeping beaver is breathing in, `asleep_for` seconds after falling asleep.
pub(crate) fn breathing_in(asleep_for: f32) -> bool {
    (asleep_for / BREATH_SECONDS).fract() >= 0.5
}

/// One of the rising sleep letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    pub glyph: char,
    pub opacity: f32,
    /// Capital height of the glyph, in cells.
    pub height: f32,
    /// Left edge, in cells from the left edge of the mascot cell.
    pub left: f32,
    /// Baseline, in cells above the ground line.
    pub baseline: f32,
}

/// The three letters, `asleep_for` seconds after falling asleep. Each takes its own third of
/// the cycle: it grows, drifts up and right with a slight wobble, and fades in then out.
#[must_use]
pub fn letters(asleep_for: f32) -> [Letter; 3] {
    [0.0, 1.0, 2.0].map(|index| letter((asleep_for / LETTER_SECONDS + index / 3.0).fract()))
}

/// The letter at progress `p` through its rise, 0.0..1.0.
fn letter(p: f32) -> Letter {
    // Measured from the top of the sleep cell in the art; the ground line is where the
    // sleep cell sits, so convert to "above the ground".
    let sleep_ground = sprites::SLEEP_GROUND / sprites::BAKED_CELL;
    let cell_height = sprites::SLEEP_HEIGHT / sprites::BAKED_CELL;
    let below_cell_top = LETTER_ORIGIN * cell_height - (LETTER_START_RISE + LETTER_RISE * p);

    Letter {
        glyph: if p < LETTER_CAPITAL_FROM { 'z' } else { 'Z' },
        opacity: (PI * p).sin().max(0.0).powf(LETTER_FADE_EXPONENT),
        height: LETTER_HEIGHT + LETTER_GROWTH * p,
        left: LETTER_LEFT + LETTER_DRIFT * p + LETTER_WOBBLE * (LETTER_WOBBLE_RATE * p).sin(),
        baseline: sleep_ground - below_cell_top,
    }
}

/// Highest point any letter reaches, in cells above the ground line.
pub(crate) fn letters_top() -> f32 {
    let last = letter(1.0);

    last.baseline + last.height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chewing_speeds_up_linearly_between_the_thresholds() {
        assert!((chew_rate(Percent::new(0.0)) - 2.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(5.0)) - 2.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(52.5)) - 6.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(100.0)) - 10.0).abs() < 1e-5);
    }

    #[test]
    fn eating_goes_on_at_idle_and_speeds_up_in_step_with_load() {
        let speed = |cpu: f32| bite_speed(Percent::new(cpu));

        assert!(speed(0.0) > 0.0, "an idle beaver still nibbles");
        assert!(
            speed(100.0) > 10.0 * speed(0.0),
            "full load eats far faster"
        );

        assert!((speed(100.0) - speed(50.0) - (speed(50.0) - speed(0.0))).abs() < 1e-6);
    }

    #[test]
    fn branch_is_replaced_below_a_little_over_half() {
        assert!(!branch_spent(0.0));
        assert!(!branch_spent(0.45));
        assert!(branch_spent(0.50));
    }

    #[test]
    fn breathing_alternates_every_one_point_six_seconds() {
        assert!(!breathing_in(0.0));
        assert!(!breathing_in(1.5));
        assert!(breathing_in(1.7));
        assert!(!breathing_in(3.3));
    }

    #[test]
    fn letters_start_invisible_small_and_lowercase() {
        let first = letter(0.0);

        assert!(first.opacity.abs() < 1e-6);
        assert_eq!(first.glyph, 'z');
        assert_eq!(letter(0.5).glyph, 'Z');
        assert!((letter(0.5).opacity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn letters_rise_grow_and_drift_right() {
        let low = letter(0.2);
        let high = letter(0.8);

        assert!(high.baseline > low.baseline);
        assert!(high.height > low.height);
        assert!(high.left > low.left);
    }

    #[test]
    fn letters_are_a_third_of_a_cycle_apart() {
        let [a, b, _] = letters(0.0);
        let [later, _, _] = letters(LETTER_SECONDS / 3.0);

        assert!((later.baseline - b.baseline).abs() < 1e-5);
        assert!(a.opacity.abs() < 1e-6);
    }

    #[test]
    fn letters_never_rise_above_their_reserved_top() {
        let top = letters_top();

        for step in 0..100_u8 {
            let p = f32::from(step) / 100.0;
            let letter = letter(p);

            assert!(letter.baseline + letter.height <= top + 1e-6);
        }
    }
}
