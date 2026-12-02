//! Fixed-size ring of recent samples for the CPU graph.

/// Samples the graph shows: one minute at the default one-second interval.
pub const HISTORY_LEN: usize = 60;

/// The last `HISTORY_LEN` samples. Starts filled with zeros so the graph has a full width
/// from the first frame, and never allocates.
#[derive(Debug, Clone)]
pub struct History {
    values: [f32; HISTORY_LEN],
    /// Index the next sample is written to, which is also the oldest sample.
    next: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            values: [0.0; HISTORY_LEN],
            next: 0,
        }
    }
}

impl History {
    /// Builds a history from samples, oldest first. Only the last `HISTORY_LEN` are kept.
    pub fn from_samples(samples: impl IntoIterator<Item = f32>) -> Self {
        let mut history = Self::default();

        for value in samples {
            history.push(value);
        }

        history
    }

    pub fn push(&mut self, value: f32) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % HISTORY_LEN;
    }

    /// All samples, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        let (newer, older) = self.values.split_at(self.next);

        older.iter().chain(newer).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_as_a_full_row_of_zeros() {
        let history = History::default();

        assert_eq!(history.iter().count(), HISTORY_LEN);
        assert!(history.iter().all(|value| value.abs() < f32::EPSILON));
    }

    #[test]
    fn iterates_oldest_first_after_wrapping() {
        let history = History::from_samples(
            (0..HISTORY_LEN + 3).map(|i| f32::from(u8::try_from(i).unwrap_or(0))),
        );

        let values: Vec<f32> = history.iter().collect();

        assert_eq!(values.len(), HISTORY_LEN);
        assert!(
            (values[0] - 3.0).abs() < f32::EPSILON,
            "three oldest samples were overwritten"
        );

        assert!((values[HISTORY_LEN - 1] - 62.0).abs() < f32::EPSILON);
        assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn the_last_push_comes_last() {
        let mut history = History::default();
        history.push(7.0);
        history.push(9.5);

        assert_eq!(history.iter().last(), Some(9.5));
    }
}
