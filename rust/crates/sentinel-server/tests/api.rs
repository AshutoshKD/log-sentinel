use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use ml_core::EngineConfig;
use sentinel_server::{api, state::AppState};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

fn app() -> (axum::Router, Arc<AppState>) {
    let st = Arc::new(AppState::new(
        EngineConfig::default(),
        5,
        1_700_000_000.0,
        100.0,
    ));
    (api::router(st.clone()), st)
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder().method(method).uri(uri);
    let req = match body {
        Some(v) => {
            b = b.header("content-type", "application/json");
            b.body(Body::from(v.to_string())).unwrap()
        }
        None => b.body(Body::empty()).unwrap(),
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn health_reports_untrained() {
    let (app, _) = app();
    let (s, v) = call(&app, "GET", "/api/health", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    assert_eq!(v["trained"], false);
}

#[tokio::test]
async fn ingest_accepts_list_and_object_and_rejects_garbage() {
    let (app, _) = app();
    let ev = json!({"ts": 10.0, "level": "error", "service": "api", "message": "boom 42"});
    let (s, v) = call(&app, "POST", "/api/logs", Some(json!([ev.clone()]))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["accepted"], 1);
    let (s, v) = call(
        &app,
        "POST",
        "/api/logs",
        Some(json!({"events": [ev.clone(), ev]})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["accepted"], 2);
    let (s, _) = call(&app, "POST", "/api/logs", Some(json!({"nope": 1}))).await;
    assert!(s.is_client_error());
    let (s, _) = call(&app, "GET", "/api/templates", None).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn logs_filtering() {
    let (app, _) = app();
    let evs = json!([
        {"ts": 1.0, "level": "info", "message": "hello world 1"},
        {"ts": 2.0, "level": "error", "message": "database exploded 2"},
    ]);
    call(&app, "POST", "/api/logs", Some(evs)).await;
    let (_, v) = call(&app, "GET", "/api/logs?level=error", None).await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (_, v) = call(&app, "GET", "/api/logs?q=HELLO", None).await;
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (_, v) = call(&app, "GET", "/api/logs?start=1.5&end=3", None).await;
    assert_eq!(v[0]["message"], "database exploded 2");
}

#[tokio::test]
async fn simulator_end_to_end_incident_detail() {
    let (app, st) = app();
    st.sim_step(60); // warmup + healthy history
    let (_, h) = call(&app, "GET", "/api/health", None).await;
    assert_eq!(h["trained"], true);
    assert_eq!(
        h["anomalies"], 0,
        "no false positives in healthy history: {h}"
    );

    let (s, _) = call(
        &app,
        "POST",
        "/api/simulator",
        Some(json!({"incident": {"kind": "bad_deploy", "windows": 3}})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    st.sim_step(5);

    let (_, list) = call(&app, "GET", "/api/anomalies", None).await;
    let list = list.as_array().unwrap();
    assert!(!list.is_empty(), "incident should be detected");
    let id = list[0]["id"].as_u64().unwrap();
    let (s, d) = call(&app, "GET", &format!("/api/anomalies/{id}"), None).await;
    assert_eq!(s, StatusCode::OK);
    let templates: Vec<String> = d["new_templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["template"].as_str().unwrap().to_string())
        .collect();
    assert!(
        templates.iter().any(|t| t.contains("NullPointerException")),
        "{templates:?}"
    );
    assert!(!d["logs"].as_array().unwrap().is_empty());
    assert!(!d["top_templates"].as_array().unwrap().is_empty());
    assert!(d["peak_score"].as_f64().unwrap() >= 1.0);

    let (_, w) = call(&app, "GET", "/api/windows?limit=10", None).await;
    assert_eq!(w.as_array().unwrap().len(), 10);
    assert!(w[0]["features"]["count"].is_number());
}

#[tokio::test]
async fn contiguous_anomalous_windows_merge_into_one_incident() {
    let (app, st) = app();
    st.sim_step(60);
    call(
        &app,
        "POST",
        "/api/simulator",
        Some(json!({"incident": {"kind": "error_spike", "windows": 4}})),
    )
    .await;
    st.sim_step(8);
    let (_, list) = call(&app, "GET", "/api/anomalies", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert!(list[0]["windows"].as_u64().unwrap() >= 2);
}

#[tokio::test]
async fn errors_are_json() {
    let (app, _) = app();
    let (s, v) = call(&app, "GET", "/api/anomalies/999", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert!(v["error"].as_str().unwrap().contains("999"));
    let (s, v) = call(
        &app,
        "POST",
        "/api/simulator",
        Some(json!({"incident": {"kind": "meteor"}})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("meteor"));
}

#[tokio::test]
async fn simulator_toggle_and_status() {
    let (app, _) = app();
    let (_, v) = call(
        &app,
        "POST",
        "/api/simulator",
        Some(json!({"running": true})),
    )
    .await;
    assert_eq!(v["running"], true);
    let (_, v) = call(&app, "GET", "/api/simulator", None).await;
    assert_eq!(v["running"], true);
    let (_, v) = call(&app, "POST", "/api/flush", None).await;
    assert_eq!(v["flushed"], false);
}

#[tokio::test]
async fn broadcast_emits_window_and_anomaly_messages() {
    let (_, st) = app();
    let mut rx = st.subscribe();
    st.sim_step(60);
    st.inject(ml_core::sim::IncidentKind::ErrorSpike, 3);
    st.sim_step(4);
    let mut kinds = std::collections::HashSet::new();
    while let Ok(m) = rx.try_recv() {
        let v: Value = serde_json::from_str(&m).unwrap();
        kinds.insert(v["type"].as_str().unwrap().to_string());
    }
    assert!(
        kinds.contains("window") && kinds.contains("anomaly"),
        "{kinds:?}"
    );
}
