//! Tumbling-window feature extraction.
use crate::types::{Level, LogEvent};
use serde::Serialize;
use std::collections::HashMap;

pub const N_FEATURES: usize = 8;
pub const FEATURE_NAMES: [&str; N_FEATURES] = [
    "count",
    "error_rate",
    "warn_rate",
    "distinct_templates",
    "new_templates",
    "template_entropy",
    "mean_latency",
    "p95_latency",
];

pub type FeatureVec = [f64; N_FEATURES];

/// A closed window of aggregated statistics.
#[derive(Debug, Clone, Serialize)]
pub struct WindowStats {
    pub start: f64,
    pub end: f64,
    pub features: FeatureVec,
    pub template_counts: HashMap<u32, u32>,
    pub new_templates: Vec<u32>,
}

#[derive(Default)]
struct Acc {
    count: u32,
    errors: u32,
    warns: u32,
    templates: HashMap<u32, u32>,
    new_templates: Vec<u32>,
    latencies: Vec<f64>,
}

pub struct WindowAggregator {
    window_secs: f64,
    current: Option<(f64, Acc)>,
    max_gap_windows: usize,
}

impl WindowAggregator {
    pub fn new(window_secs: f64) -> Self {
        assert!(window_secs > 0.0, "window must be positive");
        Self {
            window_secs,
            current: None,
            max_gap_windows: 60,
        }
    }

    pub fn window_secs(&self) -> f64 {
        self.window_secs
    }

    fn start_of(&self, ts: f64) -> f64 {
        (ts / self.window_secs).floor() * self.window_secs
    }

    /// Feed one event (already template-classified). Returns every window that closed as a result.
    /// Late events (older than the open window) are attributed to the open window.
    pub fn push(&mut self, ev: &LogEvent, template_id: u32, is_new: bool) -> Vec<WindowStats> {
        let start = self.start_of(ev.ts);
        let mut closed = Vec::new();
        match &self.current {
            None => self.current = Some((start, Acc::default())),
            Some((cur, _)) if start > *cur => {
                let cur = *cur;
                closed.extend(self.close_until(cur, start));
                self.current = Some((start, Acc::default()));
            }
            _ => {}
        }
        let (_, acc) = self.current.as_mut().unwrap();
        acc.count += 1;
        match ev.level {
            Level::Error => acc.errors += 1,
            Level::Warn => acc.warns += 1,
            _ => {}
        }
        *acc.templates.entry(template_id).or_insert(0) += 1;
        if is_new {
            acc.new_templates.push(template_id);
        }
        if let Some(l) = ev.latency_ms {
            acc.latencies.push(l);
        }
        closed
    }

    /// Close the open window plus empty gap windows up to `new_start`.
    fn close_until(&mut self, cur: f64, new_start: f64) -> Vec<WindowStats> {
        let mut out = Vec::new();
        if let Some((s, acc)) = self.current.take() {
            out.push(finish(s, self.window_secs, acc));
        }
        let mut t = cur + self.window_secs;
        let mut gaps = 0;
        while t + self.window_secs * 0.5 < new_start && gaps < self.max_gap_windows {
            out.push(finish(t, self.window_secs, Acc::default()));
            t += self.window_secs;
            gaps += 1;
        }
        out
    }

    /// Force-close the open window (end of stream / tests).
    pub fn flush(&mut self) -> Option<WindowStats> {
        self.current
            .take()
            .map(|(s, acc)| finish(s, self.window_secs, acc))
    }
}

fn finish(start: f64, width: f64, acc: Acc) -> WindowStats {
    let n = acc.count as f64;
    let (err, warn) = if acc.count > 0 {
        (acc.errors as f64 / n, acc.warns as f64 / n)
    } else {
        (0.0, 0.0)
    };
    let entropy = if acc.count > 0 {
        acc.templates
            .values()
            .map(|&c| {
                let p = c as f64 / n;
                -p * p.ln()
            })
            .sum()
    } else {
        0.0
    };
    let (mean_l, p95_l) = if acc.latencies.is_empty() {
        (0.0, 0.0)
    } else {
        let mut v = acc.latencies.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        let idx = ((v.len() as f64 * 0.95).ceil() as usize).clamp(1, v.len()) - 1;
        (mean, v[idx])
    };
    WindowStats {
        start,
        end: start + width,
        features: [
            n,
            err,
            warn,
            acc.templates.len() as f64,
            acc.new_templates.len() as f64,
            entropy,
            mean_l,
            p95_l,
        ],
        template_counts: acc.templates,
        new_templates: acc.new_templates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts: f64, level: Level, lat: Option<f64>) -> LogEvent {
        LogEvent {
            ts,
            level,
            service: "s".into(),
            message: "m".into(),
            latency_ms: lat,
        }
    }

    #[test]
    fn aggregates_a_window() {
        let mut w = WindowAggregator::new(5.0);
        assert!(w
            .push(&ev(0.5, Level::Info, Some(10.0)), 0, true)
            .is_empty());
        assert!(w
            .push(&ev(1.0, Level::Error, Some(30.0)), 1, true)
            .is_empty());
        assert!(w.push(&ev(2.0, Level::Warn, None), 0, false).is_empty());
        let closed = w.push(&ev(5.1, Level::Info, None), 0, false);
        assert_eq!(closed.len(), 1);
        let f = closed[0].features;
        assert_eq!(f[0], 3.0);
        assert!((f[1] - 1.0 / 3.0).abs() < 1e-9);
        assert!((f[2] - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(f[3], 2.0);
        assert_eq!(f[4], 2.0);
        assert!(f[5] > 0.0);
        assert_eq!(f[6], 20.0);
        assert_eq!(f[7], 30.0);
        assert_eq!(closed[0].start, 0.0);
        assert_eq!(closed[0].end, 5.0);
    }

    #[test]
    fn emits_empty_gap_windows() {
        let mut w = WindowAggregator::new(5.0);
        w.push(&ev(1.0, Level::Info, None), 0, true);
        let closed = w.push(&ev(21.0, Level::Info, None), 0, false);
        // windows [0,5) real, then [5,10), [10,15), [15,20) empty
        assert_eq!(closed.len(), 4);
        assert_eq!(closed[1].features[0], 0.0);
        assert_eq!(closed[3].start, 15.0);
    }

    #[test]
    fn late_events_go_to_open_window() {
        let mut w = WindowAggregator::new(5.0);
        w.push(&ev(12.0, Level::Info, None), 0, true);
        assert!(w.push(&ev(3.0, Level::Info, None), 0, false).is_empty());
        let last = w.flush().unwrap();
        assert_eq!(last.features[0], 2.0);
        assert_eq!(last.start, 10.0);
    }

    #[test]
    fn flush_on_empty_is_none() {
        assert!(WindowAggregator::new(1.0).flush().is_none());
    }

    #[test]
    #[should_panic]
    fn rejects_bad_window() {
        WindowAggregator::new(0.0);
    }
}
