# Log Sentinel

Real-time log anomaly detection with an LLM incident analyst.

| Layer | Language | What it does |
|---|---|---|
| `rust/crates/ml-core` | **Rust** | ML written from scratch: Drain-style template mining, tumbling-window features, **Isolation Forest**, a small **autoencoder** (SGD, no ML crates), **EWMA** z-scores, and an ensemble that flags and explains anomalies |
| `rust/crates/sentinel-server` | **Rust** | Axum REST + WebSocket API: ingestion, incident grouping, drill-down, built-in traffic simulator with injectable incidents |
| `analyst/` | **Python** | LLM service: hybrid RAG (BM25 + trigram TF-IDF, fused by RRF) over runbooks and past incidents, a tool-calling agent loop (5 tools), structured output with repair, chat sessions. Providers: `mock`, `gemini`, `ollama` |
| `frontend/` | **JavaScript** | Vanilla JS + Vite dashboard: live canvas charts, incident drill-down, "Analyze with AI", chat |

```
 logs ──► sentinel-server (Rust) ──ws/rest──► frontend (JS)
            │ ml-core: templates → windows → IForest + AE + EWMA        │
            ▼                                                           ▼
        /api/anomalies ◄── tools ── analyst (Python) ◄── /analyst/* ────┘
                                     │ RAG over runbooks   │ LLM: mock | Gemini | Ollama
```

## Quick start

```bash
make setup          # python venv + npm install
make run-rust       # terminal 1 – API on :8080 (simulator on; model warms up in ~1s)
make run-analyst    # terminal 2 – analyst on :8000 (mock LLM by default)
make run-web        # terminal 3 – dashboard on http://localhost:5173
```

Click one of the **Inject** buttons (DB pool exhaustion, Slow dependency, Bad deploy, Traffic drop), watch the
incident appear, then press **✦ Analyze with AI** or ask the chat panel a question.

Or with Docker: `docker compose up --build` (add `--profile ollama` for a local model).

### Choosing the LLM backend

```bash
LLM_PROVIDER=mock   make run-analyst                       # default; deterministic, offline, no key
LLM_PROVIDER=gemini GEMINI_API_KEY=... make run-analyst    # Google Gemini (function calling over REST)
LLM_PROVIDER=ollama OLLAMA_MODEL=llama3.1 make run-analyst # local model
```

The **mock** provider is not a canned string: it speaks the same tool-calling protocol (get_anomaly →
search_knowledge → get_logs → JSON answer) and derives its conclusions from tool results, so the whole
pipeline is exercised in tests without network access.

## How detection works

1. **Template mining** – each message is masked (`user=<*>`, numbers, ids) and clustered online (Drain-style).
2. **Windows** – 5 s tumbling windows → 8 features: volume, error/warn rate, distinct & *new* templates, template entropy, mean/p95 latency. Silent gaps become empty windows (an outage is an anomaly too).
3. **Warm-up** – the first 40 windows train scalers, an Isolation Forest (100 trees) and an autoencoder (8→5→3→5→8); thresholds are calibrated on the training scores.
4. **Scoring** – every window gets three ratios-to-threshold (IForest, AE reconstruction error, mean of the two largest EWMA |z|), combined as `0.3·IF + 0.3·AE + 0.4·EWMA`; **≥ 1.0 flags**. EWMA only learns from windows judged healthy.
5. **Explanation** – top deviating features (value, baseline, z), brand-new templates, and templates most elevated vs. the 12 preceding healthy windows. Consecutive anomalous windows merge into one incident.

## API (Rust, :8080)

`POST /api/logs` · `GET /api/windows` · `GET /api/anomalies[/:id]` · `GET /api/logs?level=&q=&start=&end=` ·
`GET /api/templates` · `GET|POST /api/simulator` · `GET /api/health` · `WS /ws` (window + anomaly events)

Ingest your own logs: `curl -XPOST localhost:8080/api/logs -H 'content-type: application/json' -d '[{"ts":1700000000,"level":"error","service":"api","message":"boom 42","latency_ms":12.5}]'`
(run the server without `--simulate`, and note the model needs ~40 windows of traffic to warm up).

## Analyst API (Python, :8000)

`POST /analyze {anomaly_id}` → structured report (summary, root cause, severity, confidence, evidence, remediation, sources, agent trace) ·
`POST /chat {message, session_id?, anomaly_id?}` · `GET /knowledge/search?q=` · `GET /health`.
Add your own runbooks by dropping markdown files into `analyst/analyst/knowledge/` (split on `##` headings).

## Tests

```bash
make test        # everything
make lint        # cargo fmt --check + clippy -D warnings
```

| Suite | Count | Highlights |
|---|---|---|
| Rust (`cargo test`) | 46 | model unit tests; end-to-end detection of all 4 incident kinds across 5 seeds with a false-positive budget; HTTP API tests via `tower::oneshot` |
| Python (`pytest`) | 51 | 98% coverage; Gemini/Ollama request+response translation, retries, error paths (HTTP mocked); agent loop with scripted + mock LLM; FastAPI via TestClient |
| JS (`vitest`) | 30 | store, API client, WebSocket reconnect/backoff, chart math, DOM rendering incl. XSS-safety of log text |

## Profiling

`make profile` prints per-stage throughput; see [docs/PROFILE.md](docs/PROFILE.md) for results and how to take flamegraphs
(`[profile.profiling]` keeps full debug info).

## Layout

```
rust/crates/ml-core/        template.rs features.rs iforest.rs autoencoder.rs ewma.rs detector.rs engine.rs sim.rs
rust/crates/sentinel-server api.rs state.rs main.rs  tests/api.rs
analyst/analyst/            agent.py tools.py api.py memory.py rag/ llm/{mock,gemini,ollama}.py knowledge/
frontend/src/               main.js api.js store.js live.js chart.js ui/*
```
