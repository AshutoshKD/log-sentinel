//! Deterministic synthetic log traffic with injectable incidents (for demo, tests and benchmarks).
use crate::types::{Level, LogEvent};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncidentKind {
    /// DB connection pool exhaustion → lots of errors.
    ErrorSpike,
    /// Slow downstream dependency → latency blow-up.
    LatencySpike,
    /// A bad deploy introduces never-seen exceptions.
    BadDeploy,
    /// Upstream outage → traffic collapses.
    TrafficDrop,
}

impl IncidentKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "error_spike" => Some(Self::ErrorSpike),
            "latency_spike" => Some(Self::LatencySpike),
            "bad_deploy" => Some(Self::BadDeploy),
            "traffic_drop" => Some(Self::TrafficDrop),
            _ => None,
        }
    }
    pub const ALL: [IncidentKind; 4] = [
        Self::ErrorSpike,
        Self::LatencySpike,
        Self::BadDeploy,
        Self::TrafficDrop,
    ];
}

pub struct Simulator {
    rng: StdRng,
    clock: f64,
    window_secs: f64,
    base_rate: f64,
    active: Option<(IncidentKind, usize)>,
}

impl Simulator {
    pub fn new(seed: u64, start_ts: f64, window_secs: f64, base_rate: f64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
            clock: start_ts,
            window_secs,
            base_rate,
            active: None,
        }
    }

    /// Start an incident lasting `windows` windows (replaces any active one).
    pub fn inject(&mut self, kind: IncidentKind, windows: usize) {
        self.active = Some((kind, windows.max(1)));
    }

    pub fn active_incident(&self) -> Option<(IncidentKind, usize)> {
        self.active
    }

    pub fn clock(&self) -> f64 {
        self.clock
    }

    fn gauss(&mut self) -> f64 {
        let (u1, u2): (f64, f64) = (self.rng.gen_range(1e-12..1.0), self.rng.gen());
        (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
    }

    /// Generate the events of the next window, advancing the virtual clock.
    pub fn next_window(&mut self) -> Vec<LogEvent> {
        let incident = self.active.map(|(k, _)| k);
        let mut n = (self.base_rate + self.gauss() * self.base_rate * 0.07).max(1.0) as usize;
        if incident == Some(IncidentKind::TrafficDrop) {
            n = (n / 12).max(1);
        }
        let t0 = self.clock;
        let w = self.window_secs;
        let mut out = Vec::with_capacity(n + 8);
        for _ in 0..n {
            let ts = t0 + self.rng.gen_range(0.0..w);
            out.push(self.normal_event(ts, incident));
        }
        if let Some(kind) = incident {
            let extra = match kind {
                IncidentKind::ErrorSpike => n * 4 / 10,
                IncidentKind::BadDeploy => n * 3 / 10,
                IncidentKind::LatencySpike => n / 8,
                IncidentKind::TrafficDrop => 0,
            };
            for _ in 0..extra {
                let ts = t0 + self.rng.gen_range(0.0..w);
                out.push(self.incident_event(ts, kind));
            }
        }
        out.sort_by(|a, b| a.ts.partial_cmp(&b.ts).unwrap());
        self.clock += w;
        if let Some((k, left)) = self.active {
            self.active = if left <= 1 { None } else { Some((k, left - 1)) };
        }
        out
    }

    fn latency(&mut self, incident: Option<IncidentKind>) -> f64 {
        let mut l = (40.0 + self.gauss() * 6.0).max(3.0);
        if self.rng.gen_bool(0.05) {
            l *= 2.0;
        }
        if incident == Some(IncidentKind::LatencySpike) {
            l *= 9.0;
        }
        l
    }

    fn normal_event(&mut self, ts: f64, incident: Option<IncidentKind>) -> LogEvent {
        let r: f64 = self.rng.gen();
        let lat = self.latency(incident);
        let id: u32 = self.rng.gen_range(1000..99999);
        let ms = lat as u32;
        match r {
            x if x < 0.30 => LogEvent::new(
                ts,
                Level::Info,
                "api",
                &format!("GET /v1/orders/{id} 200 in {ms} ms"),
            )
            .with_latency(lat),
            x if x < 0.50 => LogEvent::new(
                ts,
                Level::Info,
                "api",
                &format!("POST /v1/cart/{id} 201 in {ms} ms"),
            )
            .with_latency(lat),
            x if x < 0.65 => LogEvent::new(
                ts,
                Level::Info,
                "auth",
                &format!("User {id} authenticated via oauth"),
            ),
            x if x < 0.78 => LogEvent::new(
                ts,
                Level::Debug,
                "cache",
                &format!("Cache hit for key session:{id}"),
            ),
            x if x < 0.86 => LogEvent::new(
                ts,
                Level::Info,
                "db",
                &format!("Query executed rows={ms} took {ms} ms"),
            )
            .with_latency(lat),
            x if x < 0.92 => LogEvent::new(
                ts,
                Level::Info,
                "worker",
                &format!("Job {id} finished successfully"),
            ),
            x if x < 0.945 => LogEvent::new(
                ts,
                Level::Warn,
                "cache",
                &format!("Cache miss for key session:{id}, falling back to db"),
            ),
            x if x < 0.975 => LogEvent::new(
                ts,
                Level::Warn,
                "api",
                &format!(
                    "Retrying upstream call attempt {}",
                    self.rng.gen_range(1..3)
                ),
            ),
            x if x < 0.985 => LogEvent::new(
                ts,
                Level::Error,
                "api",
                &format!("Request {id} failed with status 500"),
            ),
            _ => LogEvent::new(
                ts,
                Level::Info,
                "scheduler",
                &format!("Heartbeat from node {}", self.rng.gen_range(1..5)),
            ),
        }
    }

    fn incident_event(&mut self, ts: f64, kind: IncidentKind) -> LogEvent {
        let id: u32 = self.rng.gen_range(1000..99999);
        match kind {
            IncidentKind::ErrorSpike => {
                if self.rng.gen_bool(0.5) {
                    LogEvent::new(
                        ts,
                        Level::Error,
                        "db",
                        &format!(
                            "Connection pool exhausted for db-primary active={} waiting={}",
                            50,
                            self.rng.gen_range(10..200)
                        ),
                    )
                } else {
                    LogEvent::new(
                        ts,
                        Level::Error,
                        "api",
                        &format!(
                            "Failed to acquire database connection after {} ms",
                            self.rng.gen_range(2000..30000)
                        ),
                    )
                }
            }
            IncidentKind::LatencySpike => LogEvent::new(
                ts,
                Level::Warn,
                "api",
                &format!(
                    "Slow response from payment-gateway took {} ms",
                    self.rng.gen_range(900..4000)
                ),
            )
            .with_latency(self.rng.gen_range(900.0..4000.0)),
            IncidentKind::BadDeploy => {
                if self.rng.gen_bool(0.6) {
                    LogEvent::new(
                        ts,
                        Level::Error,
                        "orders",
                        &format!(
                            "NullPointerException in OrderService.process at line {}",
                            self.rng.gen_range(100..400)
                        ),
                    )
                } else {
                    LogEvent::new(
                        ts,
                        Level::Error,
                        "orders",
                        &format!(
                            "Deserialization failed for payload schema v{} order {id}",
                            self.rng.gen_range(3..9)
                        ),
                    )
                }
            }
            IncidentKind::TrafficDrop => {
                LogEvent::new(ts, Level::Warn, "lb", "No healthy upstream available")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_time_ordered() {
        let mut a = Simulator::new(1, 1000.0, 5.0, 100.0);
        let mut b = Simulator::new(1, 1000.0, 5.0, 100.0);
        let (wa, wb) = (a.next_window(), b.next_window());
        assert_eq!(wa, wb);
        assert!(wa.windows(2).all(|p| p[0].ts <= p[1].ts));
        assert!(wa.iter().all(|e| e.ts >= 1000.0 && e.ts < 1005.0));
        assert_eq!(a.clock(), 1005.0);
    }

    #[test]
    fn incident_expires() {
        let mut s = Simulator::new(2, 0.0, 5.0, 50.0);
        s.inject(IncidentKind::ErrorSpike, 2);
        s.next_window();
        assert!(s.active_incident().is_some());
        s.next_window();
        assert!(s.active_incident().is_none());
    }

    #[test]
    fn traffic_drop_reduces_volume() {
        let mut s = Simulator::new(3, 0.0, 5.0, 120.0);
        let normal = s.next_window().len();
        s.inject(IncidentKind::TrafficDrop, 1);
        assert!(s.next_window().len() < normal / 4);
    }

    #[test]
    fn parse_kinds() {
        assert_eq!(
            IncidentKind::parse("bad_deploy"),
            Some(IncidentKind::BadDeploy)
        );
        assert_eq!(IncidentKind::parse("nope"), None);
        assert_eq!(IncidentKind::ALL.len(), 4);
    }
}
