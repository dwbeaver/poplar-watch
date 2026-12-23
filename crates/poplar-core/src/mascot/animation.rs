use std::f32::consts::PI;
use std::time::Duration;

use super::sprites;
use crate::metrics::Percent;

pub(crate) const CALM_BELOW: f32 = 10.0;

pub(crate) const CALM_SAMPLES: u32 = 5;

pub(crate) const WAKE_AT: f32 = 15.0;

pub(crate) const GULP_FOR: Duration = Duration::from_millis(300);
pub(crate) const REACH_FOR: Duration = Duration::from_millis(300);
pub(crate) const LIFT_FOR: Duration = Duration::from_millis(300);
pub(crate) const DROWSY_FOR: Duration = Duration::from_millis(1000);
pub(crate) const SETTLING_FOR: Duration = Duration::from_millis(500);
pub(crate) const WAKING_FOR: Duration = Duration::from_millis(400);

const BREATH_SECONDS: f32 = 3.2;

const LETTER_SECONDS: f32 = 3.6;

pub(crate) const SLEEP_FRAME: Duration = Duration::from_millis(250);

const SLOWEST_CHEW: f32 = 2.0;
const FASTEST_CHEW: f32 = 10.0;

const BUSY_AT: f32 = 60.0;

pub(crate) const TOGGLES_PER_STAGE: f32 = 12.0;

const LETTER_HEIGHT: f32 = 0.075;
const LETTER_GROWTH: f32 = 0.075;
const LETTER_LEFT: f32 = 0.60;
const LETTER_DRIFT: f32 = 0.20;
const LETTER_WOBBLE: f32 = 0.03;
const LETTER_WOBBLE_RATE: f32 = 9.0;
const LETTER_ORIGIN: f32 = 0.30;
const LETTER_START_RISE: f32 = 0.05;
const LETTER_RISE: f32 = 0.34;

const LETTER_CAPITAL_FROM: f32 = 0.34;

const LETTER_FADE_EXPONENT: f32 = 0.8;

pub(crate) fn chew_rate(cpu: Percent) -> f32 {
    let busy = ((cpu.value() - CALM_BELOW) / (BUSY_AT - CALM_BELOW)).clamp(0.0, 1.0);

    SLOWEST_CHEW + (FASTEST_CHEW - SLOWEST_CHEW) * busy
}

pub(crate) fn breathing_in(asleep_for: f32) -> bool {
    (asleep_for / BREATH_SECONDS).fract() >= 0.5
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    pub glyph: char,
    pub opacity: f32,
    pub height: f32,
    pub left: f32,
    pub baseline: f32,
}

#[must_use]
pub fn letters(asleep_for: f32) -> [Letter; 3] {
    [0.0, 1.0, 2.0].map(|index| letter((asleep_for / LETTER_SECONDS + index / 3.0).fract()))
}

fn letter(p: f32) -> Letter {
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
        assert!((chew_rate(Percent::new(10.0)) - 2.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(35.0)) - 6.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(60.0)) - 10.0).abs() < 1e-5);
        assert!((chew_rate(Percent::new(100.0)) - 10.0).abs() < 1e-5);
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
