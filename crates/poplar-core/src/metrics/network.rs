//! Network throughput from cumulative interface byte counters, and how rates are written.

use std::fmt;
use std::time::Duration;

/// Bytes received and sent since boot, summed over the physical interfaces that are up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetTotals {
    pub received: u64,
    pub sent: u64,
}

/// Transfer rates over one sampling period.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Throughput {
    pub down: Rate,
    pub up: Rate,
}

/// Remembers the previous totals so each update yields the rate since then.
#[derive(Debug, Default)]
pub(crate) struct NetMeter {
    previous: Option<NetTotals>,
}

impl NetMeter {
    /// Rates since the previous update, `elapsed` ago. A missing reading on either side, or no
    /// elapsed time, reports zero. A counter that went backwards (an adapter reset or was
    /// removed) also counts as zero rather than a huge spike.
    pub(crate) fn update(&mut self, now: Option<NetTotals>, elapsed: Duration) -> Throughput {
        let previous = std::mem::replace(&mut self.previous, now);
        let seconds = elapsed.as_secs_f64();

        let (Some(previous), Some(now)) = (previous, now) else {
            return Throughput::default();
        };

        if seconds <= 0.0 {
            return Throughput::default();
        }

        Throughput {
            down: Rate::from_delta(now.received.saturating_sub(previous.received), seconds),
            up: Rate::from_delta(now.sent.saturating_sub(previous.sent), seconds),
        }
    }
}

/// A transfer rate in bytes per second. `Display` writes it with a unit chosen so the number
/// stays below 1000, for example `86 KB/s` or `1.4 MB/s`.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Rate(f64);

impl Rate {
    #[must_use]
    pub fn from_bytes_per_second(bytes: f64) -> Self {
        Self(bytes.max(0.0))
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a byte delta over one sampling period is far below 2^53"
    )]
    fn from_delta(bytes: u64, seconds: f64) -> Self {
        Self::from_bytes_per_second(bytes as f64 / seconds)
    }
}

impl fmt::Display for Rate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const KB: f64 = 1024.0;

        // Each smaller unit with the decimals it is shown with. A unit is used while the
        // number, rounded to those decimals, stays below 1000.
        const SMALLER_UNITS: [(&str, f64, i32); 2] = [("KB/s", KB, 0), ("MB/s", KB * KB, 1)];

        for (unit, size, decimals) in SMALLER_UNITS {
            let value = self.0 / size;
            let step = 10.0_f64.powi(decimals);

            if (value * step).round() / step < 1000.0 {
                let decimals = usize::try_from(decimals).unwrap_or(0);
                return write!(f, "{value:.decimals$} {unit}");
            }
        }

        let value = self.0 / (KB * KB * KB);

        write!(f, "{value:.2} GB/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KB: f64 = 1024.0;
    const MB: f64 = KB * KB;

    fn shown(bytes_per_second: f64) -> String {
        Rate::from_bytes_per_second(bytes_per_second).to_string()
    }

    #[test]
    fn small_rates_are_whole_kilobytes() {
        assert_eq!(shown(0.0), "0 KB/s");
        assert_eq!(shown(86.0 * KB), "86 KB/s");
        assert_eq!(shown(999.0 * KB), "999 KB/s");
    }

    #[test]
    fn switches_to_megabytes_before_showing_four_digits() {
        assert_eq!(shown(999.6 * KB), "1.0 MB/s");
        assert_eq!(shown(1.4 * MB), "1.4 MB/s");
        assert_eq!(shown(999.9 * MB), "999.9 MB/s");
    }

    #[test]
    fn switches_to_gigabytes_above_999_megabytes() {
        assert_eq!(shown(999.96 * MB), "0.98 GB/s");
        assert_eq!(shown(2.5 * KB * MB), "2.50 GB/s");
    }

    #[test]
    fn rate_is_bytes_over_elapsed_time() {
        let mut meter = NetMeter::default();

        let start = NetTotals {
            received: 1_000,
            sent: 500,
        };

        let later = NetTotals {
            received: 5_000,
            sent: 1_500,
        };

        meter.update(Some(start), Duration::from_secs(1));
        let rates = meter.update(Some(later), Duration::from_secs(2));

        assert_eq!(rates.down, Rate::from_bytes_per_second(2_000.0));
        assert_eq!(rates.up, Rate::from_bytes_per_second(500.0));
    }

    #[test]
    fn counter_reset_and_missing_reading_report_zero() {
        let mut meter = NetMeter::default();

        let high = NetTotals {
            received: 9_000,
            sent: 9_000,
        };

        let reset = NetTotals {
            received: 10,
            sent: 10,
        };

        meter.update(Some(high), Duration::from_secs(1));
        assert_eq!(
            meter.update(Some(reset), Duration::from_secs(1)),
            Throughput::default()
        );

        assert_eq!(
            meter.update(None, Duration::from_secs(1)),
            Throughput::default()
        );

        assert_eq!(
            meter.update(Some(high), Duration::from_secs(1)),
            Throughput::default()
        );
    }
}
