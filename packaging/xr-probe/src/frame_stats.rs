//! Local frame pacing of the app, not display refresh, GPU time or reprojection.
use std::{collections::VecDeque, time::Instant};

const WINDOW: usize = 480;
const MIN_INTERVALS: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub(crate) fps: u32,
    pub(crate) p95_ms: u32,
}

#[derive(Default)]
pub(crate) struct FrameStats {
    last: Option<Instant>,
    intervals: VecDeque<u64>,
}

impl FrameStats {
    pub(crate) fn submitted(&mut self, now: Instant) {
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let us = now
            .saturating_duration_since(last)
            .as_micros()
            .min(u64::MAX as u128) as u64;
        if us == 0 {
            return;
        }
        if self.intervals.len() == WINDOW {
            self.intervals.pop_front();
        }
        self.intervals.push_back(us);
    }

    pub(crate) fn clear(&mut self) {
        self.last = None;
        self.intervals.clear();
    }

    pub(crate) fn summary(&self) -> Option<Summary> {
        let n = self.intervals.len();
        if n < MIN_INTERVALS {
            return None;
        }
        let total: f64 = self.intervals.iter().map(|&us| us as f64).sum();
        let rank = (n * 95).div_ceil(100) - 1;
        let mut ordered: Vec<_> = self.intervals.iter().copied().collect();
        let (_, &mut p95, _) = ordered.select_nth_unstable(rank);
        Some(Summary {
            fps: (n as f64 * 1_000_000. / total).round() as u32,
            p95_ms: (p95 as f64 / 1000.).round() as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn pace_counts_intervals_and_displays_slower_frames_at_the_95th_percentile() {
        let mut frames = FrameStats::default();
        let mut now = Instant::now();
        frames.submitted(now);
        for i in 0..100 {
            now += Duration::from_millis(if i < 90 { 10 } else { 40 });
            frames.submitted(now);
            if i < 29 {
                assert_eq!(frames.summary(), None);
            }
        }
        assert_eq!(
            frames.summary(),
            Some(Summary {
                fps: 77,
                p95_ms: 40
            })
        );
    }

    #[test]
    fn window_is_bounded_and_resume_does_not_count_time_in_pause() {
        let mut frames = FrameStats::default();
        let mut now = Instant::now();
        for _ in 0..700 {
            frames.submitted(now);
            now += Duration::from_millis(20);
        }
        assert_eq!(frames.intervals.len(), WINDOW);
        frames.clear();
        now += Duration::from_secs(60);
        for _ in 0..=MIN_INTERVALS {
            frames.submitted(now);
            now += Duration::from_millis(20);
        }
        assert_eq!(
            frames.summary(),
            Some(Summary {
                fps: 50,
                p95_ms: 20
            })
        );
    }
}
