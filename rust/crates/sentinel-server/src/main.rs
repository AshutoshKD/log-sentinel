use ml_core::{DetectorConfig, EngineConfig};
use sentinel_server::{api, state::AppState};
use std::sync::Arc;
use std::time::Duration;

fn env_or<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

#[tokio::main]
async fn main() {
    let addr: String = env_or("SENTINEL_ADDR", "0.0.0.0:8080".to_string());
    let window: f64 = env_or("SENTINEL_WINDOW_SECS", 5.0);
    let warmup: usize = env_or("SENTINEL_WARMUP", 40);
    let simulate =
        std::env::args().any(|a| a == "--simulate") || env_or("SENTINEL_SIMULATE", 0u8) == 1;
    let tick_ms: u64 = env_or("SENTINEL_TICK_MS", 500);
    let prewarm: usize = env_or("SENTINEL_PREWARM", warmup + 10);
    let rate: f64 = env_or("SENTINEL_SIM_RATE", 100.0);

    let cfg = EngineConfig {
        window_secs: window,
        detector: DetectorConfig {
            warmup_windows: warmup,
            ..Default::default()
        },
        ..Default::default()
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    // the virtual clock starts in the past so pre-warmed history ends "now"
    let state = Arc::new(AppState::new(cfg, 42, now - prewarm as f64 * window, rate));

    if simulate {
        let st = state.clone();
        println!("simulator: pre-warming {prewarm} windows");
        st.sim_step(prewarm);
        st.set_sim_running(true);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(tick_ms));
            loop {
                tick.tick().await;
                if st.sim_is_running() {
                    st.sim_step(1);
                }
            }
        });
    }

    let app = api::router(state);
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    println!("sentinel-server listening on http://{addr} (simulate={simulate})");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("serve");
}
