//! Physical memory in use.

use super::Percent;

const BYTES_PER_GB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Physical memory as `GlobalMemoryStatusEx` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryStatus {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

/// Memory in use, in the units the HUD shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MemoryUsage {
    pub used: Percent,
    pub used_gb: f32,
    pub total_gb: f32,
}

impl MemoryUsage {
    pub(crate) fn from_status(status: MemoryStatus) -> Self {
        let used_bytes = status.total_bytes.saturating_sub(status.available_bytes);
        let used_gb = gigabytes(used_bytes);
        let total_gb = gigabytes(status.total_bytes);

        let used = if status.total_bytes == 0 {
            Percent::ZERO
        } else {
            Percent::from_fraction(used_gb / total_gb)
        };

        Self {
            used,
            used_gb,
            total_gb,
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "byte counts of installed memory are far below 2^53, and gigabytes need only \
              one decimal"
)]
fn gigabytes(bytes: u64) -> f32 {
    (bytes as f64 / BYTES_PER_GB) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_is_total_minus_available() {
        let gb = 1024 * 1024 * 1024;

        let usage = MemoryUsage::from_status(MemoryStatus {
            total_bytes: 16 * gb,
            available_bytes: 4 * gb,
        });

        assert!((usage.used_gb - 12.0).abs() < 1e-4);
        assert!((usage.total_gb - 16.0).abs() < 1e-4);
        assert!((usage.used.value() - 75.0).abs() < 1e-3);
    }

    #[test]
    fn no_memory_reported_is_zero_percent() {
        let usage = MemoryUsage::from_status(MemoryStatus {
            total_bytes: 0,
            available_bytes: 0,
        });

        assert_eq!(usage.used, Percent::ZERO);
    }

    #[test]
    fn available_above_total_does_not_underflow() {
        let usage = MemoryUsage::from_status(MemoryStatus {
            total_bytes: 10,
            available_bytes: 20,
        });

        assert_eq!(usage.used, Percent::ZERO);
    }
}
