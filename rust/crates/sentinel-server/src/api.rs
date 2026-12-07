//! HTTP + WebSocket routes.
use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ml_core::sim::IncidentKind;
use ml_core::{Level, LogEvent};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use tower_http::cors::CorsLayer;

pub type Shared = Arc<AppState>;

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/logs", get(list_logs).post(ingest))
        .route("/api/flush", post(flush))
        .route("/api/windows", get(windows))
        .route("/api/anomalies", get(anomalies))
        .route("/api/anomalies/:id", get(anomaly))
        .route("/api/templates", get(templates))
        .route("/api/simulator", get(sim_get).post(sim_post))
        .route("/ws", get(ws))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

async fn health(State(s): State<Shared>) -> impl IntoResponse {
    Json(s.health())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum IngestBody {
    Batch { events: Vec<LogEvent> },
    List(Vec<LogEvent>),
}

async fn ingest(
    State(s): State<Shared>,
    Json(body): Json<IngestBody>,
) -> Result<impl IntoResponse, ApiError> {
    let events = match body {
        IngestBody::Batch { events } | IngestBody::List(events) => events,
    };
    if events.len() > 100_000 {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            "max 100000 events per request".into(),
        ));
    }
    if events.iter().any(|e| !e.ts.is_finite()) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "non-finite timestamp".into(),
        ));
    }
    let closed = s.ingest(&events);
    Ok(Json(
        json!({ "accepted": events.len(), "closed_windows": closed }),
    ))
}

async fn flush(State(s): State<Shared>) -> impl IntoResponse {
    Json(json!({ "flushed": s.flush() }))
}

#[derive(Deserialize)]
struct LimitQ {
    limit: Option<usize>,
}

async fn windows(State(s): State<Shared>, Query(q): Query<LimitQ>) -> impl IntoResponse {
    Json(s.windows(q.limit.unwrap_or(120).min(2000)))
}

async fn anomalies(State(s): State<Shared>) -> impl IntoResponse {
    Json(s.anomalies())
}

async fn anomaly(
    State(s): State<Shared>,
    Path(id): Path<u64>,
    Query(q): Query<LimitQ>,
) -> Result<impl IntoResponse, ApiError> {
    s.anomaly_detail(id, q.limit.unwrap_or(40).min(500))
        .map(Json)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("anomaly {id} not found")))
}

async fn templates(State(s): State<Shared>) -> impl IntoResponse {
    Json(s.templates())
}

#[derive(Deserialize)]
struct LogsQ {
    start: Option<f64>,
    end: Option<f64>,
    level: Option<Level>,
    q: Option<String>,
    limit: Option<usize>,
}

async fn list_logs(State(s): State<Shared>, Query(q): Query<LogsQ>) -> impl IntoResponse {
    Json(s.logs(
        q.start,
        q.end,
        q.level,
        q.q.as_deref(),
        q.limit.unwrap_or(100).min(2000),
    ))
}

async fn sim_get(State(s): State<Shared>) -> impl IntoResponse {
    Json(s.sim_status())
}

#[derive(Deserialize)]
struct SimBody {
    running: Option<bool>,
    incident: Option<IncidentBody>,
}

#[derive(Deserialize)]
struct IncidentBody {
    kind: String,
    windows: Option<usize>,
}

async fn sim_post(
    State(s): State<Shared>,
    Json(b): Json<SimBody>,
) -> Result<impl IntoResponse, ApiError> {
    if let Some(on) = b.running {
        s.set_sim_running(on);
    }
    if let Some(inc) = b.incident {
        let kind = IncidentKind::parse(&inc.kind).ok_or_else(|| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("unknown incident kind '{}'", inc.kind),
            )
        })?;
        s.inject(kind, inc.windows.unwrap_or(3).clamp(1, 60));
    }
    Ok(Json(s.sim_status()))
}

async fn ws(State(s): State<Shared>, up: WebSocketUpgrade) -> impl IntoResponse {
    up.on_upgrade(move |sock| ws_loop(sock, s))
}

async fn ws_loop(mut sock: WebSocket, s: Shared) {
    let mut rx = s.subscribe();
    loop {
        tokio::select! {
            msg = rx.recv() => match msg {
                Ok(m) => { if sock.send(Message::Text(m)).await.is_err() { break; } }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            incoming = sock.recv() => match incoming {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            }
        }
    }
}
