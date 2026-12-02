//! The mascot's behaviour: which phase it is in, and how CPU samples and the clock move it
//! on. Time is a `Duration` on any monotonic clock the caller chooses.

use std::time::Duration;

use super::animation::{
    bite_speed, branch_spent, breathing_in, chew_rate, letters, Letter, CALM_BELOW, CALM_SAMPLES,
    DROWSY_FOR, SETTLING_FOR, SLEEP_FRAME, WAKE_AT, WAKING_FOR,
};
use crate::metrics::Percent;

/// Shortest wait before the next frame, so a burst of tiny delays cannot spin the timer.
const MIN_FRAME: Duration = Duration::from_millis(20);

/// What the beaver is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Sitting and gnawing the branch, faster with more load.
    Eating,
    /// Load has been low for a while: eyes closed, still holding the branch.
    Drowsy,
    /// Lying down. The branch now rests on the ground.
    Settling,
    /// Asleep, breathing, with letters rising.
    Sleeping,
    /// Load came back: getting up, then eating a fresh branch.
    Waking,
}

/// Which image of the beaver a frame shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pose {
    MouthClosed,
    MouthOpen,
    Drowsy,
    /// Lying, eyes half open: settling down and waking up.
    Lying,
    Asleep,
    AsleepInhale,
}

impl Pose {
    /// Whether the beaver sits and holds the branch, rather than lying beside it.
    pub(crate) fn is_sitting(self) -> bool {
        match self {
            Self::MouthClosed | Self::MouthOpen | Self::Drowsy => true,
            Self::Lying | Self::Asleep | Self::AsleepInhale => false,
        }
    }
}

/// Everything needed to draw one frame of the mascot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub(crate) pose: Pose,
    /// Fraction of the held branch already eaten. Meaningless while lying down.
    pub eaten: f32,
    /// The rising letters, while asleep.
    pub letters: Option<[Letter; 3]>,
}

/// The mascot's state.
#[derive(Debug, Clone)]
pub struct Mascot {
    phase: Phase,
    /// When the current phase began.
    since: Duration,
    /// Time up to which chewing and eating have been accounted for.
    accounted: Duration,
    /// Consecutive samples below `CALM_BELOW`.
    calm_samples: u32,
    /// Load of the latest sample.
    cpu: Percent,
    /// Mouth toggles so far: the mouth is open while the whole part is odd.
    chews: f32,
    /// Fraction of the held branch eaten so far.
    eaten: f32,
}

impl Mascot {
    /// A beaver that starts eating a fresh branch at `now`.
    #[must_use]
    pub fn new(now: Duration) -> Self {
        Self {
            phase: Phase::Eating,
            since: now,
            accounted: now,
            calm_samples: 0,
            cpu: Percent::ZERO,
            chews: 0.0,
            eaten: 0.0,
        }
    }

    /// A beaver that has been in `phase` since time zero, with `eaten` of its branch gone
    /// and chewing as fast as `cpu` makes it. For rendering one fixed frame at any time.
    #[must_use]
    pub fn posed(phase: Phase, cpu: Percent, eaten: f32) -> Self {
        Self {
            phase,
            cpu,
            eaten: eaten.clamp(0.0, 1.0),
            ..Self::new(Duration::ZERO)
        }
    }

    /// Takes a CPU sample read at `now`.
    pub fn on_sample(&mut self, cpu: Percent, now: Duration) {
        self.advance(now);
        self.cpu = cpu;

        let calm = cpu.value() < CALM_BELOW;
        let woken = cpu.value() >= WAKE_AT;

        match self.phase {
            Phase::Eating if calm => {
                self.calm_samples += 1;

                if self.calm_samples >= CALM_SAMPLES {
                    self.enter(Phase::Drowsy, now);
                }
            }
            Phase::Eating => self.calm_samples = 0,
            // Not lying down yet: go straight back to the branch in hand.
            Phase::Drowsy if woken => {
                self.calm_samples = 0;
                self.enter(Phase::Eating, now);
            }
            Phase::Settling | Phase::Sleeping if woken => self.enter(Phase::Waking, now),
            Phase::Drowsy | Phase::Settling | Phase::Sleeping | Phase::Waking => {}
        }
    }

    /// Moves the clock to `now`: chews, eats, and finishes timed phases.
    pub fn advance(&mut self, now: Duration) {
        loop {
            let (end, next) = match self.phase {
                Phase::Eating => {
                    self.eat_until(now);
                    return;
                }
                Phase::Sleeping => return,
                Phase::Drowsy => (self.since + DROWSY_FOR, Phase::Settling),
                Phase::Settling => (self.since + SETTLING_FOR, Phase::Sleeping),
                Phase::Waking => (self.since + WAKING_FOR, Phase::Eating),
            };

            if now < end {
                return;
            }

            if next == Phase::Eating {
                self.eaten = 0.0;
                self.chews = 0.0;
                self.calm_samples = 0;
            }

            self.enter(next, end);
        }
    }

    fn enter(&mut self, phase: Phase, at: Duration) {
        self.phase = phase;
        self.since = at;
        self.accounted = at;
    }

    fn eat_until(&mut self, now: Duration) {
        let seconds = now.saturating_sub(self.accounted).as_secs_f32();
        self.accounted = self.accounted.max(now);

        self.chews += chew_rate(self.cpu) * seconds;
        self.eaten += bite_speed(self.cpu) * seconds;

        if branch_spent(self.eaten) {
            self.eaten = 0.0;
        }
    }

    /// The frame to show at `now`, which may be later than the last `advance`.
    #[must_use]
    pub fn frame(&self, now: Duration) -> Frame {
        let in_phase = now.saturating_sub(self.since).as_secs_f32();

        let (pose, letters) = match self.phase {
            Phase::Eating => {
                let pose = if self.chews_at(now) % 2.0 >= 1.0 {
                    Pose::MouthOpen
                } else {
                    Pose::MouthClosed
                };

                (pose, None)
            }
            Phase::Drowsy => (Pose::Drowsy, None),
            Phase::Settling | Phase::Waking => (Pose::Lying, None),
            Phase::Sleeping if breathing_in(in_phase) => {
                (Pose::AsleepInhale, Some(letters(in_phase)))
            }
            Phase::Sleeping => (Pose::Asleep, Some(letters(in_phase))),
        };

        Frame {
            pose,
            eaten: self.eaten,
            letters,
        }
    }

    fn chews_at(&self, now: Duration) -> f32 {
        let pending = now.saturating_sub(self.accounted).as_secs_f32();

        self.chews + chew_rate(self.cpu) * pending
    }

    /// How long after `now` the picture next changes, or a timed phase ends.
    #[must_use]
    pub fn next_change_in(&self, now: Duration) -> Duration {
        let wait = match self.phase {
            Phase::Eating => {
                let chews = self.chews_at(now);
                let to_next_toggle = (chews.floor() + 1.0 - chews) / chew_rate(self.cpu);
                Duration::from_secs_f32(to_next_toggle.max(0.0))
            }
            Phase::Sleeping => SLEEP_FRAME,
            Phase::Drowsy => (self.since + DROWSY_FOR).saturating_sub(now),
            Phase::Settling => (self.since + SETTLING_FOR).saturating_sub(now),
            Phase::Waking => (self.since + WAKING_FOR).saturating_sub(now),
        };

        wait.max(MIN_FRAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn cpu(value: f32) -> Percent {
        Percent::new(value)
    }

    /// A mascot fed `count` calm samples one second apart, starting at 1 s.
    fn after_calm_samples(count: u64) -> Mascot {
        let mut mascot = Mascot::new(at(0));

        for second in 1..=count {
            mascot.on_sample(cpu(2.0), at(second * 1000));
        }

        mascot
    }

    fn asleep() -> Mascot {
        let mut mascot = after_calm_samples(5);
        mascot.advance(at(5000 + 1500));
        mascot
    }

    #[test]
    fn four_calm_samples_keep_it_eating_and_the_fifth_makes_it_drowsy() {
        assert_eq!(after_calm_samples(4).phase, Phase::Eating);
        assert_eq!(after_calm_samples(5).phase, Phase::Drowsy);
    }

    #[test]
    fn a_busy_sample_restarts_the_calm_count() {
        let mut mascot = after_calm_samples(4);
        mascot.on_sample(cpu(6.0), at(5000));

        for second in 6..=9 {
            mascot.on_sample(cpu(1.0), at(second * 1000));
        }

        assert_eq!(mascot.phase, Phase::Eating);
    }

    #[test]
    fn drowsy_lasts_a_second_then_settling_half_a_second() {
        let mut mascot = after_calm_samples(5);

        mascot.advance(at(5999));
        assert_eq!(mascot.phase, Phase::Drowsy);

        mascot.advance(at(6000));
        assert_eq!(mascot.phase, Phase::Settling);

        mascot.advance(at(6499));
        assert_eq!(mascot.phase, Phase::Settling);

        mascot.advance(at(6500));
        assert_eq!(mascot.phase, Phase::Sleeping);
    }

    #[test]
    fn a_long_gap_runs_through_every_timed_phase() {
        let mut mascot = after_calm_samples(5);

        mascot.advance(at(60_000));

        assert_eq!(mascot.phase, Phase::Sleeping);
    }

    #[test]
    fn load_between_the_thresholds_does_not_wake_it() {
        let mut mascot = asleep();

        mascot.on_sample(cpu(7.9), at(7000));

        assert_eq!(mascot.phase, Phase::Sleeping);
    }

    #[test]
    fn eight_percent_wakes_it_and_it_eats_a_fresh_branch_after_waking() {
        let mut mascot = asleep();

        mascot.on_sample(cpu(8.0), at(7000));
        assert_eq!(mascot.phase, Phase::Waking);

        mascot.advance(at(7399));
        assert_eq!(mascot.phase, Phase::Waking);

        mascot.advance(at(7400));
        assert_eq!(mascot.phase, Phase::Eating);
        assert!(mascot.eaten.abs() < 1e-6);
    }

    #[test]
    fn waking_while_settling_also_gets_up_first() {
        let mut mascot = after_calm_samples(5);
        mascot.advance(at(6100));

        mascot.on_sample(cpu(50.0), at(6200));

        assert_eq!(mascot.phase, Phase::Waking);
    }

    #[test]
    fn load_while_drowsy_returns_to_the_same_branch() {
        let mut mascot = Mascot::posed(Phase::Eating, cpu(2.0), 0.2);

        for second in 1..=5 {
            mascot.on_sample(cpu(2.0), at(second * 1000));
        }

        let eaten = mascot.eaten;
        assert_eq!(mascot.phase, Phase::Drowsy);

        mascot.on_sample(cpu(30.0), at(5500));

        assert_eq!(mascot.phase, Phase::Eating);
        assert!((mascot.eaten - eaten).abs() < 1e-6);
    }

    #[test]
    fn samples_while_waking_are_ignored() {
        let mut mascot = asleep();
        mascot.on_sample(cpu(90.0), at(7000));

        mascot.on_sample(cpu(1.0), at(7100));

        assert_eq!(mascot.phase, Phase::Waking);
    }

    #[test]
    fn eating_progresses_with_time_and_faster_under_load() {
        let eaten_after = |load: f32, millis: u64| {
            let mut mascot = Mascot::new(at(0));
            mascot.on_sample(cpu(load), at(0));
            mascot.advance(at(millis));
            mascot.eaten
        };

        let one_second = eaten_after(40.0, 1000);

        assert!(one_second > 0.0);
        assert!((eaten_after(40.0, 2000) - 2.0 * one_second).abs() < 1e-5);
        assert!(eaten_after(80.0, 1000) > one_second);
    }

    #[test]
    fn nothing_is_eaten_while_drowsy() {
        let mut mascot = after_calm_samples(5);
        let eaten = mascot.eaten;

        mascot.advance(at(5900));

        assert!((mascot.eaten - eaten).abs() < f32::EPSILON);
    }

    #[test]
    fn a_new_branch_appears_once_the_old_one_is_short() {
        let mut mascot = Mascot::new(at(0));
        mascot.on_sample(cpu(100.0), at(0));
        let mut most_eaten = 0.0_f32;
        let mut previous = 0.0;

        for tick in 1..=60 {
            mascot.advance(at(tick * 50));
            most_eaten = most_eaten.max(mascot.eaten);

            if mascot.eaten < previous {
                assert!(mascot.eaten < 0.1, "restarted near a whole branch");
            }

            previous = mascot.eaten;
        }

        assert!(
            most_eaten < 0.5,
            "never shorter than the replacement length"
        );

        assert!(most_eaten > 0.45, "eaten close to the replacement length");
    }

    #[test]
    fn mouth_toggles_ten_times_a_second_at_full_load() {
        let mut mascot = Mascot::new(at(0));
        mascot.on_sample(cpu(100.0), at(0));
        let mut toggles = 0;
        let mut previous = mascot.frame(at(0)).pose;

        // Samples from 5 ms to 1005 ms see the toggles at 100, 200, ... 1000 ms.
        for millis in (5..=1005).step_by(10) {
            let pose = mascot.frame(at(millis)).pose;
            toggles += u32::from(pose != previous);
            previous = pose;
        }

        assert_eq!(toggles, 10);
    }

    #[test]
    fn next_frame_waits_for_the_next_mouth_toggle() {
        let mut mascot = Mascot::new(at(0));
        mascot.on_sample(cpu(5.0), at(0));

        let close = |wait: Duration, millis: u64| wait.abs_diff(at(millis)) < at(1);

        assert!(close(mascot.next_change_in(at(0)), 500));
        assert!(close(mascot.next_change_in(at(400)), 100));
    }

    #[test]
    fn timed_phases_wake_the_timer_exactly_when_they_end() {
        let mascot = after_calm_samples(5);

        assert_eq!(mascot.next_change_in(at(5250)), at(750));
    }

    #[test]
    fn sleeping_frames_carry_letters_and_breathe() {
        let mascot = Mascot::posed(Phase::Sleeping, cpu(1.0), 0.0);

        let out = mascot.frame(at(100));
        let breathing = mascot.frame(at(2000));

        assert_eq!(out.pose, Pose::Asleep);
        assert_eq!(breathing.pose, Pose::AsleepInhale);
        assert!(out.letters.is_some());
        assert!(
            mascot.next_change_in(at(0)) >= at(200),
            "sleep animates slowly"
        );
    }

    #[test]
    fn lying_poses_are_not_sitting() {
        assert!(Pose::MouthOpen.is_sitting());
        assert!(!Pose::Lying.is_sitting());
    }
}
