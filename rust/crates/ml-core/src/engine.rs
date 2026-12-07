//! Glue: template mining → windowing → anomaly detection.
use crate::detector::{Detector, DetectorConfig, Verdict};
use crate::features::{WindowAggregator, WindowStats};
use crate::template::TemplateMiner;
use crate::types::LogEvent;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub window_secs: f64,
    pub template_similarity: f64,
    pub detector: DetectorConfig,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            window_secs: 5.0,
            template_similarity: 0.6,
            detector: DetectorConfig::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct WindowReport {
    pub stats: WindowStats,
    pub verdict: Option<Verdict>,
}

pub struct Engine {
    miner: TemplateMiner,
    agg: WindowAggregator,
    detector: Detector,
}

impl Engine {
    pub fn new(cfg: EngineConfig) -> Self {
        Self {
            miner: TemplateMiner::new(cfg.template_similarity),
            agg: WindowAggregator::new(cfg.window_secs),
            detector: Detector::new(cfg.detector),
        }
    }

    /// Ingest one event. Returns `(template_id, windows_closed_by_this_event)`.
    pub fn ingest(&mut self, ev: &LogEvent) -> (u32, Vec<WindowReport>) {
        let (tid, is_new) = self.miner.add(&ev.message);
        let closed = self.agg.push(ev, tid, is_new);
        (tid, closed.into_iter().map(|s| self.score(s)).collect())
    }

    pub fn flush(&mut self) -> Option<WindowReport> {
        self.agg.flush().map(|s| self.score(s))
    }

    fn score(&mut self, stats: WindowStats) -> WindowReport {
        let verdict = self.detector.observe(&stats.features);
        WindowReport { stats, verdict }
    }

    pub fn miner(&self) -> &TemplateMiner {
        &self.miner
    }

    pub fn detector(&self) -> &Detector {
        &self.detector
    }

    pub fn window_secs(&self) -> f64 {
        self.agg.window_secs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{IncidentKind, Simulator};

    fn run_windows(engine: &mut Engine, sim: &mut Simulator, n: usize) -> Vec<WindowReport> {
        let mut out = Vec::new();
        for _ in 0..n {
            for ev in sim.next_window() {
                out.extend(engine.ingest(&ev).1);
            }
        }
        out
    }

    #[test]
    fn detects_every_incident_kind_across_seeds() {
        for seed in [7, 8, 9, 10, 11] {
            detects_every_incident_kind(seed);
        }
    }

    fn detects_every_incident_kind(seed: u64) {
        let mut engine = Engine::new(EngineConfig::default());
        let mut sim = Simulator::new(seed, 1_700_000_000.0, 5.0, 100.0);
        run_windows(&mut engine, &mut sim, 45); // warmup + settle
        assert!(engine.detector().is_trained());

        // healthy stretch
        let healthy = run_windows(&mut engine, &mut sim, 80);
        let fp = healthy
            .iter()
            .filter(|r| r.verdict.as_ref().is_some_and(|v| v.is_anomaly))
            .count();
        assert!(fp <= 4, "seed {seed}: false positives {fp}/80");

        for kind in IncidentKind::ALL {
            sim.inject(kind, 3);
            let reports = run_windows(&mut engine, &mut sim, 4); // 3 incident windows + 1 closing
            let hits = reports
                .iter()
                .filter(|r| r.verdict.as_ref().is_some_and(|v| v.is_anomaly))
                .count();
            assert!(
                hits >= 2,
                "seed {seed} {kind:?}: only {hits} anomalous windows of {}",
                reports.len()
            );
            run_windows(&mut engine, &mut sim, 25); // recover; EWMA must settle back
        }
    }

    #[test]
    fn bad_deploy_surfaces_new_templates() {
        let mut engine = Engine::new(EngineConfig::default());
        let mut sim = Simulator::new(11, 0.0, 5.0, 100.0);
        run_windows(&mut engine, &mut sim, 60);
        sim.inject(IncidentKind::BadDeploy, 2);
        let reports = run_windows(&mut engine, &mut sim, 3);
        assert!(reports.iter().any(|r| !r.stats.new_templates.is_empty()));
        let t: Vec<String> = engine
            .miner()
            .clusters()
            .iter()
            .map(|c| c.template())
            .collect();
        assert!(t.iter().any(|s| s.contains("NullPointerException")));
    }

    #[test]
    fn flush_returns_open_window() {
        let mut e = Engine::new(EngineConfig::default());
        e.ingest(&LogEvent::new(
            1.0,
            crate::types::Level::Info,
            "x",
            "hello 1",
        ));
        assert!(e.flush().is_some());
        assert!(e.flush().is_none());
    }
}
