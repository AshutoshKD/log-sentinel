from __future__ import annotations

import json
from typing import Any

import httpx
import pytest

from analyst.rag import load_knowledge_base
from analyst.sentinel_client import SentinelClient

T0 = 1_700_000_000.0


def _log(i: int, level: str, msg: str) -> dict[str, Any]:
    return {"ts": T0 + i, "level": level, "service": "api", "message": msg, "template_id": 1, "latency_ms": None}


def _anomaly(kind: str) -> dict[str, Any]:
    base = {"id": 7, "start": T0, "end": T0 + 15, "windows": 3, "peak_score": 3.1, "severity": "high",
            "components": {"iforest": 1.3, "autoencoder": 2.0, "ewma": 3.5}, "new_templates": [], "top_templates": [], "logs": []}
    if kind == "db_pool":
        base.update(
            contributions=[{"feature": "error_rate", "value": 0.31, "baseline": 0.02, "z": 18.0}],
            top_templates=[{"id": 4, "template": "Connection pool exhausted for db-primary active=<*> waiting=<*>", "count": 120, "baseline_per_window": 0.0}],
            logs=[_log(1, "error", "Connection pool exhausted for db-primary active=50 waiting=88"),
                  _log(2, "error", "Failed to acquire database connection after 9000 ms")])
    elif kind == "latency":
        base.update(
            contributions=[{"feature": "mean_latency", "value": 410.0, "baseline": 41.0, "z": 25.0},
                           {"feature": "p95_latency", "value": 900.0, "baseline": 90.0, "z": 20.0}],
            top_templates=[{"id": 5, "template": "Slow response from payment-gateway took <*> ms", "count": 40, "baseline_per_window": 0.0}],
            logs=[_log(1, "warn", "Slow response from payment-gateway took 2300 ms")])
    elif kind == "bad_deploy":
        base.update(
            contributions=[{"feature": "new_templates", "value": 2.0, "baseline": 0.01, "z": 9.0}],
            new_templates=[{"id": 9, "template": "NullPointerException in OrderService.process at line <*>"}],
            top_templates=[{"id": 9, "template": "NullPointerException in OrderService.process at line <*>", "count": 60, "baseline_per_window": 0.0}],
            logs=[_log(1, "error", "NullPointerException in OrderService.process at line 212")])
    elif kind == "traffic_drop":
        base.update(
            contributions=[{"feature": "count", "value": 8.0, "baseline": 100.0, "z": -12.0}],
            top_templates=[{"id": 2, "template": "No healthy upstream available", "count": 8, "baseline_per_window": 0.0}],
            logs=[_log(1, "warn", "No healthy upstream available")])
    elif kind == "unknown":
        base.update(contributions=[{"feature": "template_entropy", "value": 1.0, "baseline": 1.8, "z": -5.0}],
                    top_templates=[{"id": 1, "template": "Heartbeat from node <*>", "count": 5, "baseline_per_window": 1.0}], logs=[])
    return base


ANOMALIES = {k: _anomaly(k) for k in ("db_pool", "latency", "bad_deploy", "traffic_drop", "unknown")}


class FakeSentinel:
    """httpx MockTransport handler emulating the Rust API."""

    def __init__(self, anomaly: dict[str, Any] | None = None, fail: bool = False):
        self.anomaly, self.fail, self.requests = anomaly, fail, []

    def __call__(self, req: httpx.Request) -> httpx.Response:
        self.requests.append(req)
        if self.fail:
            raise httpx.ConnectError("boom")
        p = req.url.path
        if p == "/api/health":
            return httpx.Response(200, json={"status": "ok", "trained": True})
        if p.startswith("/api/anomalies/"):
            aid = int(p.rsplit("/", 1)[1])
            if self.anomaly and aid == self.anomaly["id"]:
                return httpx.Response(200, json=self.anomaly)
            return httpx.Response(404, json={"error": "nope"})
        if p == "/api/anomalies":
            a = self.anomaly
            return httpx.Response(200, json=[{k: a[k] for k in a if k not in ("top_templates", "logs")}] if a else [])
        if p == "/api/logs":
            level = req.url.params.get("level")
            logs = [l for l in (self.anomaly or {}).get("logs", []) if not level or l["level"] == level]
            return httpx.Response(200, json=logs)
        if p == "/api/windows":
            w = {"start": T0, "end": T0 + 5, "features": {"count": 100.0, "error_rate": 0.02}, "verdict": None, "incident_id": None}
            return httpx.Response(200, json=[w])
        return httpx.Response(404, json={"error": p})


@pytest.fixture(scope="session")
def kb():
    return load_knowledge_base()


@pytest.fixture
def make_sentinel():
    def _make(kind: str | None = "db_pool", fail: bool = False) -> SentinelClient:
        fake = FakeSentinel(ANOMALIES[kind] if kind else None, fail)
        c = SentinelClient(client=httpx.Client(transport=httpx.MockTransport(fake), base_url="http://sentinel"))
        c.fake = fake  # type: ignore[attr-defined]
        return c
    return _make
