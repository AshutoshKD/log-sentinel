import json

import httpx
import pytest

from analyst.sentinel_client import SentinelClient, SentinelError
from analyst.tools import MAX_RESULT_CHARS, ToolError, ToolRegistry


def reg(make_sentinel, kb, kind="db_pool"):
    return ToolRegistry(make_sentinel(kind), kb)


def test_tool_specs_are_valid_json_schema(make_sentinel, kb):
    specs = reg(make_sentinel, kb).specs()
    assert {s.name for s in specs} == {"get_anomaly", "get_recent_anomalies", "get_logs", "get_metrics", "search_knowledge"}
    for s in specs:
        assert s.parameters["type"] == "object" and s.description
        assert set(s.parameters["required"]) <= set(s.parameters["properties"])


def test_get_anomaly_compacts_payload(make_sentinel, kb):
    out = json.loads(reg(make_sentinel, kb).call("get_anomaly", {"anomaly_id": "7"}))  # str → int coerced
    assert out["id"] == 7 and out["severity"] == "high"
    assert out["deviating_metrics"][0] == {"metric": "error_rate", "value": 0.31, "baseline": 0.02, "z": 18.0}
    assert out["sample_logs"][0]["msg"].startswith("Connection pool")
    assert out["start"].count(":") == 2


def test_recent_logs_metrics(make_sentinel, kb):
    r = reg(make_sentinel, kb)
    recent = json.loads(r.call("get_recent_anomalies", {"limit": 3}))
    assert recent[0]["id"] == 7 and recent[0]["top_metric"] == "error_rate"
    logs = json.loads(r.call("get_logs", {"level": "error", "limit": 5}))
    assert len(logs) == 2 and all(l["lvl"] == "error" for l in logs)
    metrics = json.loads(r.call("get_metrics", {}))
    assert metrics[0]["count"] == 100.0 and metrics[0]["anomaly"] is False


def test_search_tracks_references(make_sentinel, kb):
    r = reg(make_sentinel, kb)
    hits = json.loads(r.call("search_knowledge", {"query": "connection pool exhausted", "k": 2}))
    assert len(hits) == 2 and "source" in hits[0]
    assert "runbook_db_connection_pool" in r.references


def test_validation_errors(make_sentinel, kb):
    r = reg(make_sentinel, kb)
    with pytest.raises(ToolError, match="unknown tool"):
        r.call("rm_rf", {})
    with pytest.raises(ToolError, match="missing required"):
        r.call("get_anomaly", {})
    with pytest.raises(ToolError, match="must be integer"):
        r.call("get_anomaly", {"anomaly_id": "abc"})
    with pytest.raises(ToolError, match="level"):
        r.call("get_logs", {"level": "loud"})


def test_hallucinated_args_ignored_and_not_found_surfaces(make_sentinel, kb):
    r = reg(make_sentinel, kb)
    assert json.loads(r.call("get_metrics", {"limit": 1, "bogus": 1}))
    with pytest.raises(SentinelError, match="not found"):
        r.call("get_anomaly", {"anomaly_id": 999})


def test_results_are_truncated(make_sentinel, kb):
    r = reg(make_sentinel, kb)
    r.sentinel.logs = lambda *a, **k: [{"ts": 1.0, "level": "info", "service": "s", "message": "x" * 200}] * 100  # type: ignore
    out = r.call("get_logs", {"limit": 50})
    assert len(out) <= MAX_RESULT_CHARS + 20 and out.endswith("[truncated]")


def test_client_errors(make_sentinel):
    down = make_sentinel("db_pool", fail=True)
    with pytest.raises(SentinelError, match="unreachable"):
        down.health()
    c = SentinelClient(client=httpx.Client(transport=httpx.MockTransport(lambda r: httpx.Response(500, text="x")), base_url="http://s"))
    with pytest.raises(SentinelError, match="500"):
        c.windows()


def test_client_omits_none_params(make_sentinel):
    c = make_sentinel("db_pool")
    c.logs(level="error", limit=3)
    q = dict(c.fake.requests[-1].url.params)
    assert q == {"level": "error", "limit": "3"}
