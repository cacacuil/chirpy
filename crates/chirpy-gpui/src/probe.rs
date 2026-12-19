//! `--frame-times`: how far apart the window's frames came while something
//! kept it busy, for BENCHMARKS.md.
//!
//! The shell notes when each frame renders; on quit the gaps between frames
//! that followed one another (closer than [`IDLE`]) are summarised. While the
//! window keeps up, the gaps are its refresh interval; a frame that takes
//! longer to build or paint widens them. The window being idle is not a slow
//! frame, so longer gaps are left out.

use std::time::{Duration, Instant};

/// A gap this long means the window had nothing to draw.
const IDLE: Duration = Duration::from_millis(100);

/// The frames of one run.
#[derive(Default)]
pub struct Frames {
    at: Vec<Instant>,
}

/// What the gaps between busy frames came to.
#[derive(Debug, PartialEq)]
pub struct Summary {
    /// How many gaps were counted.
    pub gaps: usize,
    /// The median gap.
    pub median: Duration,
    /// The gap 95 in 100 stayed within.
    pub p95: Duration,
    /// The longest gap.
    pub max: Duration,
}

impl Frames {
    /// Notes a frame.
    pub fn frame(&mut self) {
        self.at.push(Instant::now());
    }

    /// The gaps between busy frames, or `None` with fewer than two.
    pub fn summary(&self) -> Option<Summary> {
        summarise(
            self.at
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .filter(|gap| *gap < IDLE)
                .collect(),
        )
    }
}

fn summarise(mut gaps: Vec<Duration>) -> Option<Summary> {
    if gaps.is_empty() {
        return None;
    }
    gaps.sort();
    let at = |share: f64| gaps[((gaps.len() - 1) as f64 * share).round() as usize];
    Some(Summary {
        gaps: gaps.len(),
        median: at(0.5),
        p95: at(0.95),
        max: *gaps.last()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_are_ranked_and_idle_ones_are_left_out() {
        let ms = Duration::from_millis;
        let mut gaps: Vec<Duration> = (1..=100).map(ms).collect();
        let summary = summarise(gaps.clone()).unwrap();
        assert_eq!(summary.gaps, 100);
        assert_eq!(summary.median, ms(51));
        assert_eq!(summary.p95, ms(95));
        assert_eq!(summary.max, ms(100));
        gaps.clear();
        assert_eq!(summarise(gaps), None);

        let start = Instant::now();
        let frames = Frames {
            at: vec![start, start + ms(16), start + ms(32), start + ms(900)],
        };
        let summary = frames.summary().unwrap();
        assert_eq!(summary.gaps, 2);
        assert_eq!(summary.max, ms(16));
    }
}
