//! CPU load from the system-wide idle, kernel and user time counters.

use super::Percent;

/// Cumulative processor times summed over all cores, in 100 ns units, as `GetSystemTimes`
/// reports them. Kernel time includes idle time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

/// Remembers the previous reading so each update yields the load since then.
#[derive(Debug, Default)]
pub(crate) struct CpuMeter {
    previous: Option<CpuTimes>,
}

impl CpuMeter {
    /// Load since the previous update. The first update, and an update with no elapsed
    /// processor time, report zero.
    pub(crate) fn update(&mut self, now: CpuTimes) -> Percent {
        let Some(previous) = self.previous.replace(now) else {
            return Percent::ZERO;
        };

        let idle = now.idle.saturating_sub(previous.idle);
        let total = (now.kernel + now.user).saturating_sub(previous.kernel + previous.user);

        if total == 0 {
            return Percent::ZERO;
        }

        let busy = 1.0 - ratio(idle, total);

        Percent::from_fraction(busy)
    }
}

/// `part / whole` for counter deltas.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "deltas over one sampling period are far below 2^53, and the ratio lies in \
              0.0..=1.0, where f32 rounding is far below display precision"
)]
fn ratio(part: u64, whole: u64) -> f32 {
    (part as f64 / whole as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(idle: u64, kernel: u64, user: u64) -> CpuTimes {
        CpuTimes { idle, kernel, user }
    }

    #[test]
    fn first_update_has_nothing_to_compare_against() {
        let mut meter = CpuMeter::default();

        assert_eq!(meter.update(times(500, 900, 300)), Percent::ZERO);
    }

    #[test]
    fn load_is_the_busy_share_of_elapsed_time() {
        let mut meter = CpuMeter::default();
        meter.update(times(1_000, 2_000, 1_000));

        // 400 of the 1000 new ticks were idle; kernel time includes idle.
        let load = meter.update(times(1_400, 2_700, 1_300));

        assert!((load.value() - 60.0).abs() < 1e-4);
    }

    #[test]
    fn zero_delta_reports_zero_instead_of_dividing_by_zero() {
        let mut meter = CpuMeter::default();
        meter.update(times(10, 20, 30));

        assert_eq!(meter.update(times(10, 20, 30)), Percent::ZERO);
    }

    #[test]
    fn fully_idle_and_fully_busy_hit_the_ends() {
        let mut meter = CpuMeter::default();
        meter.update(times(0, 0, 0));

        assert_eq!(meter.update(times(100, 100, 0)), Percent::ZERO);
        assert!((meter.update(times(100, 150, 50)).value() - 100.0).abs() < 1e-4);
    }
}
