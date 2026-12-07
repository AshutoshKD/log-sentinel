//! `ml-core`: streaming log anomaly detection written from scratch in Rust.
pub mod autoencoder;
pub mod detector;
pub mod engine;
pub mod ewma;
pub mod features;
pub mod iforest;
pub mod sim;
pub mod template;
pub mod types;

pub use detector::{Detector, DetectorConfig, Severity, Verdict};
pub use engine::{Engine, EngineConfig, WindowReport};
pub use types::{Level, LogEvent};
