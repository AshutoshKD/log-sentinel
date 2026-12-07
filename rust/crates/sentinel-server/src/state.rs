//! Shared application state: engine + bounded history + broadcast channel.
use ml_core::detector::{Components, Contribution, Severity, Verdict};
use ml_core::sim::{IncidentKind, Simulator};
use ml_core::{Engine, EngineConfig, Level, LogEvent, WindowReport};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use tokio::sync::broadcast;

const MAX_LOGS: usize = 50_000;
const MAX_WINDOWS: usize = 2_000;

#[derive(Debug, Clone, Serialize)]
pub struct StoredLog {
    pub ts: f64,
    pub level: Level,
    pub service: String,
    pub message: String,
    pub template_id: u32,
    pub latency_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowDto {
    pub start: f64,
    pub end: f64,
    pub features: BTreeMap<&'static str, f64>,
    pub verdict: Option<Verdict>,
    pub incident_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateRef {
    pub id: u32,
    pub template: String,
}

/// One incident = a run of consecutive anomalous windows.
#[derive(Debug, Clone, Serialize)]
pub struct Anomaly {
    pub id: u64,
    pub start: f64,
    pub end: f64,
    pub windows: u32,
    pub peak_score: f64,
    pub severity: Severity,
    pub components: Components,
    pub contributions: Vec<Contribution>,
    pub new_templates: Vec<TemplateRef>,
}

struct WindowRec {
    dto: WindowDto,
    template_counts: HashMap<u32, u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SimStatus {
    pub running: bool,
    pub active_incident: Option<&'static str>,
    pub incident_windows_left: usize,
    pub clock: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateStat {
    pub id: u32,
    pub template: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopTemplate {
    pub id: u32,
    pub template: String,
    pub count: u32,
    /// Average count per healthy window just before the incident.
    pub baseline_per_window: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnomalyDetail {
    #[serde(flatten)]
    pub anomaly: Anomaly,
    pub top_templates: Vec<TopTemplate>,
    pub logs: Vec<StoredLog>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Health {
    pub status: &'static str,
    pub trained: bool,
    pub warmup: (usize, usize),
    pub windows_seen: usize,
    pub anomalies: usize,
    pub templates: usize,
    pub logs_buffered: usize,
}

struct Inner {
    engine: Engine,
    logs: VecDeque<StoredLog>,
    windows: VecDeque<WindowRec>,
    anomalies: Vec<Anomaly>,
    next_id: u64,
    sim: Simulator,
    sim_running: bool,
}

pub struct AppState {
    inner: Mutex<Inner>,
    tx: broadcast::Sender<String>,
}

impl AppState {
    pub fn new(cfg: EngineConfig, sim_seed: u64, sim_start: f64, sim_rate: f64) -> Self {
        let window = cfg.window_secs;
        let (tx, _) = broadcast::channel(256);
        Self {
            inner: Mutex::new(Inner {
                engine: Engine::new(cfg),
                logs: VecDeque::new(),
                windows: VecDeque::new(),
                anomalies: Vec::new(),
                next_id: 1,
                sim: Simulator::new(sim_seed, sim_start, window, sim_rate),
                sim_running: false,
            }),
            tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn broadcast(&self, kind: &str, data: &impl Serialize) {
        if let Ok(s) = serde_json::to_string(&serde_json::json!({ "type": kind, "data": data })) {
            let _ = self.tx.send(s); // no receivers is fine
        }
    }

    /// Ingest a batch; returns the number of windows closed.
    pub fn ingest(&self, events: &[LogEvent]) -> usize {
        let mut out: Vec<(&'static str, serde_json::Value)> = Vec::new();
        let closed = {
            let mut g = self.lock();
            let mut closed = 0;
            for ev in events {
                let (tid, reports) = g.engine.ingest(ev);
                g.logs.push_back(StoredLog {
                    ts: ev.ts,
                    level: ev.level,
                    service: ev.service.clone(),
                    message: ev.message.clone(),
                    template_id: tid,
                    latency_ms: ev.latency_ms,
                });
                if g.logs.len() > MAX_LOGS {
                    g.logs.pop_front();
                }
                for r in reports {
                    closed += 1;
                    Self::record(&mut g, r, &mut out);
                }
            }
            closed
        };
        for (k, v) in out {
            self.broadcast(k, &v);
        }
        closed
    }

    pub fn flush(&self) -> bool {
        let mut out = Vec::new();
        let did = {
            let mut g = self.lock();
            match g.engine.flush() {
                Some(r) => {
                    Self::record(&mut g, r, &mut out);
                    true
                }
                None => false,
            }
        };
        for (k, v) in out {
            self.broadcast(k, &v);
        }
        did
    }

    fn record(g: &mut Inner, r: WindowReport, out: &mut Vec<(&'static str, serde_json::Value)>) {
        let flagged = r.verdict.as_ref().filter(|v| v.is_anomaly).cloned();
        let mut incident_id = None;
        if let Some(v) = flagged {
            let new_templates: Vec<TemplateRef> = r
                .stats
                .new_templates
                .iter()
                .filter_map(|&id| {
                    g.engine.miner().get(id).map(|c| TemplateRef {
                        id,
                        template: c.template(),
                    })
                })
                .collect();
            // extend the open incident if this window is contiguous with it
            let extend = g
                .anomalies
                .last()
                .is_some_and(|a| (a.end - r.stats.start).abs() < 1e-6);
            if extend {
                let a = g.anomalies.last_mut().unwrap();
                a.end = r.stats.end;
                a.windows += 1;
                if v.score > a.peak_score {
                    a.peak_score = v.score;
                    a.severity = v.severity;
                    a.components = v.components.clone();
                    a.contributions = v.contributions.clone();
                }
                for t in new_templates {
                    if !a.new_templates.iter().any(|x| x.id == t.id) {
                        a.new_templates.push(t);
                    }
                }
                incident_id = Some(a.id);
            } else {
                let id = g.next_id;
                g.next_id += 1;
                g.anomalies.push(Anomaly {
                    id,
                    start: r.stats.start,
                    end: r.stats.end,
                    windows: 1,
                    peak_score: v.score,
                    severity: v.severity,
                    components: v.components.clone(),
                    contributions: v.contributions.clone(),
                    new_templates,
                });
                incident_id = Some(id);
            }
            let a = g.anomalies.last().unwrap().clone();
            out.push(("anomaly", serde_json::to_value(&a).unwrap_or_default()));
        }
        let mut features = BTreeMap::new();
        for (n, v) in ml_core::features::FEATURE_NAMES
            .iter()
            .zip(r.stats.features.iter())
        {
            features.insert(*n, *v);
        }
        let dto = WindowDto {
            start: r.stats.start,
            end: r.stats.end,
            features,
            verdict: r.verdict,
            incident_id,
        };
        out.insert(
            0,
            ("window", serde_json::to_value(&dto).unwrap_or_default()),
        );
        g.windows.push_back(WindowRec {
            dto,
            template_counts: r.stats.template_counts,
        });
        if g.windows.len() > MAX_WINDOWS {
            g.windows.pop_front();
        }
    }

    pub fn health(&self) -> Health {
        let g = self.lock();
        Health {
            status: "ok",
            trained: g.engine.detector().is_trained(),
            warmup: g.engine.detector().warmup_progress(),
            windows_seen: g.windows.len(),
            anomalies: g.anomalies.len(),
            templates: g.engine.miner().len(),
            logs_buffered: g.logs.len(),
        }
    }

    pub fn windows(&self, limit: usize) -> Vec<WindowDto> {
        let g = self.lock();
        let skip = g.windows.len().saturating_sub(limit);
        g.windows.iter().skip(skip).map(|w| w.dto.clone()).collect()
    }

    pub fn anomalies(&self) -> Vec<Anomaly> {
        let mut v = self.lock().anomalies.clone();
        v.reverse(); // newest first
        v
    }

    pub fn templates(&self) -> Vec<TemplateStat> {
        let g = self.lock();
        let mut v: Vec<TemplateStat> = g
            .engine
            .miner()
            .clusters()
            .iter()
            .map(|c| TemplateStat {
                id: c.id,
                template: c.template(),
                count: c.count,
            })
            .collect();
        v.sort_by_key(|t| std::cmp::Reverse(t.count));
        v
    }

    pub fn logs(
        &self,
        start: Option<f64>,
        end: Option<f64>,
        level: Option<Level>,
        q: Option<&str>,
        limit: usize,
    ) -> Vec<StoredLog> {
        let g = self.lock();
        let q = q.map(|s| s.to_lowercase());
        let mut v: Vec<StoredLog> = g
            .logs
            .iter()
            .rev()
            .filter(|l| start.is_none_or(|s| l.ts >= s) && end.is_none_or(|e| l.ts < e))
            .filter(|l| level.is_none_or(|lv| l.level == lv))
            .filter(|l| {
                q.as_ref()
                    .is_none_or(|q| l.message.to_lowercase().contains(q))
            })
            .take(limit)
            .cloned()
            .collect();
        v.reverse();
        v
    }

    pub fn anomaly_detail(&self, id: u64, log_limit: usize) -> Option<AnomalyDetail> {
        let g = self.lock();
        let a = g.anomalies.iter().find(|a| a.id == id)?.clone();
        // template counts inside the incident
        let mut counts: HashMap<u32, u32> = HashMap::new();
        for w in g
            .windows
            .iter()
            .filter(|w| w.dto.start >= a.start - 1e-6 && w.dto.end <= a.end + 1e-6)
        {
            for (t, c) in &w.template_counts {
                *counts.entry(*t).or_insert(0) += c;
            }
        }
        // baseline = up to 12 healthy windows before the incident
        let base: Vec<&WindowRec> = g
            .windows
            .iter()
            .filter(|w| w.dto.end <= a.start + 1e-6 && w.dto.incident_id.is_none())
            .rev()
            .take(12)
            .collect();
        let mut top: Vec<TopTemplate> = counts
            .iter()
            .filter_map(|(&t, &c)| {
                let tpl = g.engine.miner().get(t)?.template();
                let b = if base.is_empty() {
                    0.0
                } else {
                    base.iter()
                        .map(|w| *w.template_counts.get(&t).unwrap_or(&0) as f64)
                        .sum::<f64>()
                        / base.len() as f64
                };
                Some(TopTemplate {
                    id: t,
                    template: tpl,
                    count: c,
                    baseline_per_window: b,
                })
            })
            .collect();
        // rank by how much the template exceeds its baseline
        let w = a.windows.max(1) as f64;
        top.sort_by(|x, y| {
            let sx = x.count as f64 - x.baseline_per_window * w;
            let sy = y.count as f64 - y.baseline_per_window * w;
            sy.partial_cmp(&sx).unwrap_or(std::cmp::Ordering::Equal)
        });
        top.truncate(8);

        let new_ids: Vec<u32> = a.new_templates.iter().map(|t| t.id).collect();
        let mut logs: Vec<StoredLog> = g
            .logs
            .iter()
            .filter(|l| l.ts >= a.start && l.ts < a.end)
            .filter(|l| l.level >= Level::Warn || new_ids.contains(&l.template_id))
            .take(log_limit)
            .cloned()
            .collect();
        if logs.len() < log_limit / 4 {
            logs.extend(
                g.logs
                    .iter()
                    .filter(|l| l.ts >= a.start && l.ts < a.end && l.level < Level::Warn)
                    .take(10)
                    .cloned(),
            );
            logs.sort_by(|x, y| x.ts.partial_cmp(&y.ts).unwrap_or(std::cmp::Ordering::Equal));
        }
        Some(AnomalyDetail {
            anomaly: a,
            top_templates: top,
            logs,
        })
    }

    // ---- simulator ----
    pub fn sim_status(&self) -> SimStatus {
        let g = self.lock();
        let act = g.sim.active_incident();
        SimStatus {
            running: g.sim_running,
            active_incident: act.map(|(k, _)| kind_name(k)),
            incident_windows_left: act.map_or(0, |(_, n)| n),
            clock: g.sim.clock(),
        }
    }

    pub fn set_sim_running(&self, on: bool) {
        self.lock().sim_running = on;
    }

    pub fn inject(&self, kind: IncidentKind, windows: usize) {
        self.lock().sim.inject(kind, windows);
    }

    /// Generate and ingest `n` simulated windows (used by the ticker and for pre-warming).
    pub fn sim_step(&self, n: usize) -> usize {
        let mut total = 0;
        for _ in 0..n {
            let events = self.lock().sim.next_window();
            total += self.ingest(&events);
        }
        total
    }

    pub fn sim_is_running(&self) -> bool {
        self.lock().sim_running
    }
}

pub fn kind_name(k: IncidentKind) -> &'static str {
    match k {
        IncidentKind::ErrorSpike => "error_spike",
        IncidentKind::LatencySpike => "latency_spike",
        IncidentKind::BadDeploy => "bad_deploy",
        IncidentKind::TrafficDrop => "traffic_drop",
    }
}
