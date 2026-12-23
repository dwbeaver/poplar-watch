//! System load figures computed from raw OS counters. Pure arithmetic: the counters are read
//! in `poplar_win32::counters` and handed in, so everything here is testable without Windows.

pub mod cpu;
pub mod history;
pub mod memory;
pub mod network;

use std::fmt;
use std::time::Duration;

use cpu::{CpuMeter, CpuTimes};
use history::History;
use memory::{MemoryStatus, MemoryUsage};
use network::{NetMeter, NetTotals, Throughput};

/// A share of something, always within 0..=100.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Percent(f32);

impl Percent {
    pub const ZERO: Self = Self(0.0);

    /// Clamps into 0..=100. NaN becomes 0.
    #[must_use]
    pub fn new(value: f32) -> Self {
        if value.is_nan() {
            return Self::ZERO;
        }

        Self(value.clamp(0.0, 100.0))
    }

    #[must_use]
    pub fn from_fraction(fraction: f32) -> Self {
        Self::new(fraction * 100.0)
    }

    #[must_use]
    pub fn value(self) -> f32 {
        self.0
    }

    #[must_use]
    pub fn fraction(self) -> f32 {
        self.0 / 100.0
    }
}

/// Whole percent, as the HUD and the tray tooltip show it: `48%`.
impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.0}%", self.0)
    }
}

/// One reading of every raw counter, taken together.
#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub cpu: CpuTimes,
    pub memory: MemoryStatus,
    /// `None` when the interface table could not be read this time.
    pub network: Option<NetTotals>,
}

/// What the HUD shows for one sampling period.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sample {
    pub cpu: Percent,
    pub memory: MemoryUsage,
    pub network: Throughput,
}

/// Turns successive readings into samples and keeps the CPU history for the graph.
#[derive(Debug, Default)]
pub struct Metrics {
    cpu: CpuMeter,
    network: NetMeter,
    cpu_history: History,
    latest: Sample,
}

impl Metrics {
    /// Records a reading taken `elapsed` after the previous one.
    pub fn record(&mut self, reading: Reading, elapsed: Duration) -> Sample {
        let cpu = self.cpu.update(reading.cpu);
        let memory = MemoryUsage::from_status(reading.memory);
        let network = self.network.update(reading.network, elapsed);
        self.cpu_history.push(cpu.value());

        self.latest = Sample {
            cpu,
            memory,
            network,
        };

        self.latest
    }

    #[must_use]
    pub fn latest(&self) -> Sample {
        self.latest
    }

    #[must_use]
    pub fn cpu_history(&self) -> &History {
        &self.cpu_history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_is_clamped_and_nan_is_zero() {
        assert!((Percent::new(140.0).value() - 100.0).abs() < f32::EPSILON);
        assert!(Percent::new(-3.0).value().abs() < f32::EPSILON);
        assert!(Percent::new(f32::NAN).value().abs() < f32::EPSILON);
    }

    #[test]
    fn percent_reads_as_a_whole_number() {
        assert_eq!(Percent::new(47.6).to_string(), "48%");
        assert_eq!(Percent::ZERO.to_string(), "0%");
    }

    #[test]
    fn record_feeds_the_history_with_each_cpu_sample() {
        let mut metrics = Metrics::default();

        let memory = MemoryStatus {
            total_bytes: 100,
            available_bytes: 50,
        };

        let first = Reading {
            cpu: CpuTimes {
                idle: 0,
                kernel: 0,
                user: 0,
            },
            memory,
            network: None,
        };

        let second = Reading {
            cpu: CpuTimes {
                idle: 25,
                kernel: 50,
                user: 50,
            },
            ..first
        };

        metrics.record(first, Duration::from_secs(1));
        let sample = metrics.record(second, Duration::from_secs(1));

        assert!((sample.cpu.value() - 75.0).abs() < 1e-4);
        assert_eq!(
            metrics.cpu_history().iter().last(),
            Some(sample.cpu.value())
        );
    }
}
