//! Throughput / latency profile of each pipeline stage.
//!
//!   cargo run --release -p ml-core --example profile
//!   cargo run --profile profiling -p ml-core --example profile -- 2000   # then: perf record / flamegraph
use ml_core::autoencoder::Autoencoder;
use ml_core::features::N_FEATURES;
use ml_core::iforest::IsolationForest;
use ml_core::sim::Simulator;
use ml_core::template::TemplateMiner;
use ml_core::{Engine, EngineConfig, LogEvent};
use std::time::{Duration, Instant};

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed())
}

fn main() {
    let n_windows: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);
    let mut sim = Simulator::new(1, 0.0, 5.0, 200.0);
    let (events, gen_t): (Vec<LogEvent>, _) =
        timed(|| (0..n_windows).flat_map(|_| sim.next_window()).collect());
    let n = events.len();
    println!("generated {n} events in {gen_t:?}\n");

    let (_, t) = timed(|| {
        let mut m = TemplateMiner::default();
        for e in &events {
            m.add(&e.message);
        }
        m.len()
    });
    report("template mining", n, t);

    let (_, t) = timed(|| {
        let mut e = Engine::new(EngineConfig::default());
        for ev in &events {
            e.ingest(ev);
        }
    });
    report("full engine (mine+window+detect)", n, t);

    let data: Vec<Vec<f64>> = (0..60)
        .map(|i| {
            (0..N_FEATURES)
                .map(|j| ((i * 7 + j * 3) % 11) as f64 / 11.0)
                .collect()
        })
        .collect();
    let (forest, t) = timed(|| IsolationForest::fit(&data, 100, 64, 1));
    println!("{:<36} {:>10.2?}", "isolation forest fit (100 trees)", t);
    let (_, t) = timed(|| (0..100_000).map(|_| forest.score(&data[3])).sum::<f64>());
    report("isolation forest score", 100_000, t);

    let mut ae = Autoencoder::new(&[N_FEATURES, 5, 3, 5, N_FEATURES], 1);
    let (_, t) = timed(|| ae.train(&data, 300, 0.01, 1));
    println!("{:<36} {:>10.2?}", "autoencoder train (300 epochs)", t);
    let (_, t) = timed(|| (0..100_000).map(|_| ae.error(&data[3])).sum::<f64>());
    report("autoencoder inference", 100_000, t);
}

fn report(name: &str, n: usize, t: Duration) {
    let per = t.as_nanos() as f64 / n as f64;
    println!(
        "{name:<36} {t:>10.2?}   {:>12.0} ops/s   {per:>8.0} ns/op",
        n as f64 / t.as_secs_f64()
    );
}
