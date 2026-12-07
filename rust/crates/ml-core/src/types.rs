//! Shared data types.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[serde(alias = "trace")]
    Debug,
    Info,
    #[serde(alias = "warning")]
    Warn,
    #[serde(alias = "fatal", alias = "critical")]
    Error,
}

impl Level {
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
}

/// One raw log line. `ts` is unix epoch seconds (fractional allowed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEvent {
    pub ts: f64,
    pub level: Level,
    #[serde(default)]
    pub service: String,
    pub message: String,
    #[serde(default)]
    pub latency_ms: Option<f64>,
}

impl LogEvent {
    pub fn new(ts: f64, level: Level, service: &str, message: &str) -> Self {
        Self {
            ts,
            level,
            service: service.into(),
            message: message.into(),
            latency_ms: None,
        }
    }
    pub fn with_latency(mut self, ms: f64) -> Self {
        self.latency_ms = Some(ms);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_ordering_and_aliases() {
        assert!(
            Level::Debug < Level::Info && Level::Info < Level::Warn && Level::Warn < Level::Error
        );
        let l: Level = serde_json::from_str("\"warning\"").unwrap();
        assert_eq!(l, Level::Warn);
        let l: Level = serde_json::from_str("\"fatal\"").unwrap();
        assert_eq!(l, Level::Error);
        assert_eq!(Level::Error.as_str(), "error");
    }

    #[test]
    fn event_defaults() {
        let e: LogEvent =
            serde_json::from_str(r#"{"ts":1.5,"level":"info","message":"hi"}"#).unwrap();
        assert_eq!(e.service, "");
        assert!(e.latency_ms.is_none());
    }
}
