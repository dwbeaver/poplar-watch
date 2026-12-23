use std::time::Duration;

use super::animation::{
    breathing_in, chew_rate, letters, Letter, CALM_BELOW, CALM_SAMPLES, DROWSY_FOR, GULP_FOR,
    LIFT_FOR, REACH_FOR, SETTLING_FOR, SLEEP_FRAME, TOGGLES_PER_STAGE, WAKE_AT, WAKING_FOR,
};
use crate::metrics::Percent;

const MIN_FRAME: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Eating,
    Gulp,
    Reach,
    Lift,
    Drowsy,
    Settling,
    Sleeping,
    Waking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage(u8);

impl Stage {
    pub const COUNT: usize = 5;

    pub const FIRST: Self = Self(1);

    #[must_use]
    pub fn new(number: u8) -> Option<Self> {
        (1..=5).contains(&number).then_some(Self(number))
    }

    pub(crate) fn index(self) -> usize {
        usize::from(self.0 - 1)
    }

    fn next(self) -> Option<Self> {
        Self::new(self.0 + 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouth {
    Closed,
    Open,
}

impl Mouth {
    fn after(toggles: f32) -> Self {
        if toggles % 2.0 >= 1.0 {
            Self::Open
        } else {
            Self::Closed
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Eating(Stage, Mouth),
    Gulp,
    Reach,
    Lift,
    Drowsy,
    Lying,
    Asleep,
    AsleepInhale,
}

impl Pose {
    pub const ALL: [Self; 17] = [
        Self::Eating(Stage(1), Mouth::Closed),
        Self::Eating(Stage(1), Mouth::Open),
        Self::Eating(Stage(2), Mouth::Closed),
        Self::Eating(Stage(2), Mouth::Open),
        Self::Eating(Stage(3), Mouth::Closed),
        Self::Eating(Stage(3), Mouth::Open),
        Self::Eating(Stage(4), Mouth::Closed),
        Self::Eating(Stage(4), Mouth::Open),
        Self::Eating(Stage(5), Mouth::Closed),
        Self::Eating(Stage(5), Mouth::Open),
        Self::Gulp,
        Self::Reach,
        Self::Lift,
        Self::Drowsy,
        Self::Lying,
        Self::Asleep,
        Self::AsleepInhale,
    ];

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::Eating(stage, Mouth::Closed) => stage.index() * 2,
            Self::Eating(stage, Mouth::Open) => stage.index() * 2 + 1,
            Self::Gulp => 10,
            Self::Reach => 11,
            Self::Lift => 12,
            Self::Drowsy => 13,
            Self::Lying => 14,
            Self::Asleep => 15,
            Self::AsleepInhale => 16,
        }
    }

    pub(crate) fn is_sitting(self) -> bool {
        match self {
            Self::Eating(..) | Self::Gulp | Self::Reach | Self::Lift | Self::Drowsy => true,
            Self::Lying | Self::Asleep | Self::AsleepInhale => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub pose: Pose,
    pub letters: Option<[Letter; 3]>,
}

#[derive(Debug, Clone)]
pub struct Mascot {
    phase: Phase,
    since: Duration,
    accounted: Duration,
    calm_samples: u32,
    cpu: Percent,
    stage: Stage,
    toggles: f32,
}

impl Mascot {
    #[must_use]
    pub fn new(now: Duration) -> Self {
        Self {
            phase: Phase::Eating,
            since: now,
            accounted: now,
            calm_samples: 0,
            cpu: Percent::ZERO,
            stage: Stage::FIRST,
            toggles: 0.0,
        }
    }

    #[must_use]
    pub fn posed(phase: Phase, cpu: Percent, stage: Stage, mouth: Mouth) -> Self {
        let toggles = match mouth {
            Mouth::Closed => 0.0,
            Mouth::Open => 1.0,
        };

        Self {
            phase,
            cpu,
            stage,
            toggles,
            ..Self::new(Duration::ZERO)
        }
    }

    pub fn on_sample(&mut self, cpu: Percent, now: Duration) {
        self.advance(now);
        self.cpu = cpu;

        let calm = cpu.value() < CALM_BELOW;
        let woken = cpu.value() >= WAKE_AT;

        match self.phase {
            Phase::Eating | Phase::Gulp | Phase::Reach | Phase::Lift if calm => {
                self.calm_samples += 1;

                if self.phase == Phase::Eating && self.calm_samples >= CALM_SAMPLES {
                    self.enter(Phase::Drowsy, now);
                }
            }
            Phase::Eating | Phase::Gulp | Phase::Reach | Phase::Lift => self.calm_samples = 0,
            Phase::Drowsy if woken => {
                self.calm_samples = 0;
                self.enter(Phase::Eating, now);
            }
            Phase::Settling | Phase::Sleeping if woken => {
                self.calm_samples = 0;
                self.enter(Phase::Waking, now);
            }
            Phase::Drowsy | Phase::Settling | Phase::Sleeping | Phase::Waking => {}
        }
    }

    pub fn advance(&mut self, now: Duration) {
        loop {
            let (length, next) = match self.phase {
                Phase::Eating => match self.eat_until(now) {
                    Some(finished) => {
                        self.enter(Phase::Gulp, finished);
                        continue;
                    }
                    None => return,
                },
                Phase::Sleeping => return,
                Phase::Gulp => (GULP_FOR, Phase::Reach),
                Phase::Reach => (REACH_FOR, Phase::Lift),
                Phase::Lift => (LIFT_FOR, Phase::Eating),
                Phase::Drowsy => (DROWSY_FOR, Phase::Settling),
                Phase::Settling => (SETTLING_FOR, Phase::Sleeping),
                Phase::Waking => (WAKING_FOR, Phase::Reach),
            };

            let end = self.since + length;

            if now < end {
                return;
            }

            if next == Phase::Eating {
                self.stage = Stage::FIRST;
                self.toggles = 0.0;
            }

            self.enter(next, end);
        }
    }

    fn enter(&mut self, phase: Phase, at: Duration) {
        self.phase = phase;
        self.since = at;
        self.accounted = at;
    }

    fn eat_until(&mut self, now: Duration) -> Option<Duration> {
        let rate = chew_rate(self.cpu);

        loop {
            let available = now.saturating_sub(self.accounted).as_secs_f32();
            let to_stage_end = (TOGGLES_PER_STAGE - self.toggles) / rate;

            if available < to_stage_end {
                self.toggles += rate * available;
                self.accounted = self.accounted.max(now);

                return None;
            }

            self.accounted += Duration::from_secs_f32(to_stage_end.max(0.0));
            self.toggles = 0.0;

            match self.stage.next() {
                Some(next) => self.stage = next,
                None => return Some(self.accounted),
            }
        }
    }

    #[must_use]
    pub fn frame(&self, now: Duration) -> Frame {
        let in_phase = now.saturating_sub(self.since).as_secs_f32();

        let (pose, letters) = match self.phase {
            Phase::Eating => (Pose::Eating(self.stage, Mouth::after(self.toggles)), None),
            Phase::Gulp => (Pose::Gulp, None),
            Phase::Reach => (Pose::Reach, None),
            Phase::Lift => (Pose::Lift, None),
            Phase::Drowsy => (Pose::Drowsy, None),
            Phase::Settling | Phase::Waking => (Pose::Lying, None),
            Phase::Sleeping if breathing_in(in_phase) => {
                (Pose::AsleepInhale, Some(letters(in_phase)))
            }
            Phase::Sleeping => (Pose::Asleep, Some(letters(in_phase))),
        };

        Frame { pose, letters }
    }

    #[must_use]
    pub fn next_change_in(&self, now: Duration) -> Duration {
        let timed = |length: Duration| (self.since + length).saturating_sub(now);

        let wait = match self.phase {
            Phase::Eating => {
                let to_toggle = (self.toggles.floor() + 1.0 - self.toggles) / chew_rate(self.cpu);

                (self.accounted + Duration::from_secs_f32(to_toggle.max(0.0))).saturating_sub(now)
            }
            Phase::Sleeping => SLEEP_FRAME,
            Phase::Gulp => timed(GULP_FOR),
            Phase::Reach => timed(REACH_FOR),
            Phase::Lift => timed(LIFT_FOR),
            Phase::Drowsy => timed(DROWSY_FOR),
            Phase::Settling => timed(SETTLING_FOR),
            Phase::Waking => timed(WAKING_FOR),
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

    fn stage(number: u8) -> Stage {
        Stage::new(number).unwrap_or(Stage::FIRST)
    }

    fn after_calm_samples(count: u64) -> Mascot {
        let mut mascot = Mascot::new(at(0));

        for second in 1..=count {
            mascot.on_sample(cpu(2.0), at(second * 1000));
        }

        mascot
    }

    fn asleep() -> Mascot {
        let mut mascot = after_calm_samples(5);
        mascot.advance(at(6500));
        mascot
    }

    fn seen_at(mascot: &mut Mascot, millis: u64) -> (Phase, Pose) {
        mascot.advance(at(millis));

        (mascot.phase, mascot.frame(at(millis)).pose)
    }

    #[test]
    fn stages_outside_one_to_five_do_not_exist() {
        assert_eq!(Stage::new(0), None);
        assert_eq!(Stage::new(6), None);
        assert_eq!(Stage::new(5).map(Stage::index), Some(4));
    }

    #[test]
    fn every_pose_is_listed_at_its_index() {
        for (place, pose) in Pose::ALL.into_iter().enumerate() {
            assert_eq!(pose.index(), place, "{pose:?}");
        }
    }

    #[test]
    fn four_calm_samples_keep_it_eating_and_the_fifth_makes_it_drowsy() {
        assert_eq!(after_calm_samples(4).phase, Phase::Eating);
        assert_eq!(after_calm_samples(5).phase, Phase::Drowsy);
    }

    #[test]
    fn a_busy_sample_restarts_the_calm_count() {
        let mut mascot = after_calm_samples(4);
        mascot.on_sample(cpu(12.0), at(5000));

        for second in 6..=9 {
            mascot.on_sample(cpu(1.0), at(second * 1000));
        }

        assert_eq!(mascot.phase, Phase::Eating);
    }

    #[test]
    fn drowsy_lasts_a_second_then_settling_half_a_second() {
        let mut mascot = after_calm_samples(5);

        assert_eq!(seen_at(&mut mascot, 5999), (Phase::Drowsy, Pose::Drowsy));
        assert_eq!(seen_at(&mut mascot, 6000), (Phase::Settling, Pose::Lying));
        assert_eq!(seen_at(&mut mascot, 6499).0, Phase::Settling);
        assert_eq!(seen_at(&mut mascot, 6500).0, Phase::Sleeping);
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

        mascot.on_sample(cpu(14.9), at(7000));

        assert_eq!(mascot.phase, Phase::Sleeping);
    }

    #[test]
    fn waking_gets_up_reaches_lifts_and_eats_a_whole_branch() {
        let mut mascot = asleep();
        mascot.on_sample(cpu(15.0), at(7000));

        assert_eq!(seen_at(&mut mascot, 7000), (Phase::Waking, Pose::Lying));
        assert_eq!(seen_at(&mut mascot, 7399).0, Phase::Waking);
        assert_eq!(seen_at(&mut mascot, 7400), (Phase::Reach, Pose::Reach));
        assert_eq!(seen_at(&mut mascot, 7699).0, Phase::Reach);
        assert_eq!(seen_at(&mut mascot, 7700), (Phase::Lift, Pose::Lift));
        assert_eq!(seen_at(&mut mascot, 7999).0, Phase::Lift);

        assert_eq!(
            seen_at(&mut mascot, 8000),
            (Phase::Eating, Pose::Eating(stage(1), Mouth::Closed))
        );
    }

    #[test]
    fn waking_while_settling_also_gets_up_first() {
        let mut mascot = after_calm_samples(5);
        mascot.advance(at(6100));

        mascot.on_sample(cpu(50.0), at(6200));

        assert_eq!(mascot.phase, Phase::Waking);
    }

    #[test]
    fn load_while_drowsy_returns_to_the_same_stage() {
        let mut mascot = Mascot::posed(Phase::Eating, cpu(2.0), stage(3), Mouth::Closed);

        for second in 1..=5 {
            mascot.on_sample(cpu(2.0), at(second * 1000));
        }

        assert_eq!(mascot.phase, Phase::Drowsy);

        mascot.on_sample(cpu(30.0), at(5500));

        assert_eq!(mascot.phase, Phase::Eating);
        assert_eq!(mascot.stage, stage(3));
    }

    #[test]
    fn samples_while_waking_are_ignored() {
        let mut mascot = asleep();
        mascot.on_sample(cpu(90.0), at(7000));

        mascot.on_sample(cpu(1.0), at(7100));

        assert_eq!(mascot.phase, Phase::Waking);
    }

    #[test]
    fn the_stage_advances_after_twelve_toggles() {
        let mut mascot = Mascot::new(at(0));

        assert_eq!(
            seen_at(&mut mascot, 5999).1,
            Pose::Eating(stage(1), Mouth::Open)
        );
        assert_eq!(
            seen_at(&mut mascot, 6000).1,
            Pose::Eating(stage(2), Mouth::Closed)
        );
        assert_eq!(
            seen_at(&mut mascot, 6500).1,
            Pose::Eating(stage(2), Mouth::Open)
        );
        assert_eq!(
            seen_at(&mut mascot, 24_000).1,
            Pose::Eating(stage(5), Mouth::Closed)
        );
    }

    #[test]
    fn a_finished_stub_is_swallowed_and_replaced() {
        let mut mascot = Mascot::new(at(0));

        assert_eq!(
            seen_at(&mut mascot, 29_999).1,
            Pose::Eating(stage(5), Mouth::Open)
        );
        assert_eq!(seen_at(&mut mascot, 30_000), (Phase::Gulp, Pose::Gulp));
        assert_eq!(seen_at(&mut mascot, 30_299).0, Phase::Gulp);
        assert_eq!(seen_at(&mut mascot, 30_300), (Phase::Reach, Pose::Reach));
        assert_eq!(seen_at(&mut mascot, 30_600), (Phase::Lift, Pose::Lift));

        assert_eq!(
            seen_at(&mut mascot, 30_900).1,
            Pose::Eating(stage(1), Mouth::Closed)
        );
    }

    #[test]
    fn one_long_step_lands_in_the_new_branch_sequence_at_the_right_point() {
        let mut mascot = Mascot::new(at(0));

        assert_eq!(seen_at(&mut mascot, 30_450).0, Phase::Reach);
    }

    #[test]
    fn full_load_eats_a_branch_five_times_faster_than_idle() {
        let mut mascot = Mascot::new(at(0));
        mascot.on_sample(cpu(100.0), at(0));

        assert_eq!(seen_at(&mut mascot, 5990).0, Phase::Eating);
        assert_eq!(seen_at(&mut mascot, 6010).0, Phase::Gulp);
    }

    #[test]
    fn calm_samples_during_a_new_branch_count_but_drowsiness_waits_for_eating() {
        let mut mascot = Mascot::new(at(0));

        for millis in [26_000, 27_000, 28_000, 29_000, 30_100] {
            mascot.on_sample(cpu(1.0), at(millis));
        }

        assert_eq!(
            mascot.phase,
            Phase::Gulp,
            "the fifth sample came during the gulp"
        );

        mascot.on_sample(cpu(1.0), at(31_000));

        assert_eq!(mascot.phase, Phase::Drowsy);
    }

    #[test]
    fn mouth_toggles_ten_times_a_second_at_full_load() {
        let mut mascot = Mascot::new(at(0));
        mascot.on_sample(cpu(100.0), at(0));
        let mut toggles = 0;
        let mut previous = mascot.frame(at(0)).pose;

        for millis in (5..=1005).step_by(10) {
            let pose = seen_at(&mut mascot, millis).1;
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

        mascot.advance(at(700));

        assert!(close(mascot.next_change_in(at(700)), 300));
    }

    #[test]
    fn timed_phases_wake_the_timer_exactly_when_they_end() {
        let mascot = after_calm_samples(5);

        assert_eq!(mascot.next_change_in(at(5250)), at(750));
    }

    #[test]
    fn sleeping_frames_carry_letters_and_breathe() {
        let mascot = Mascot::posed(Phase::Sleeping, cpu(1.0), stage(1), Mouth::Closed);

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
    fn a_posed_mascot_shows_the_requested_frame() {
        let open = Mascot::posed(Phase::Eating, cpu(30.0), stage(4), Mouth::Open);

        assert_eq!(open.frame(at(0)).pose, Pose::Eating(stage(4), Mouth::Open));
    }
}
