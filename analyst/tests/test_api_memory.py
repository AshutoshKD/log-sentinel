import pytest
from fastapi.testclient import TestClient

from analyst.api import create_app
from analyst.config import Settings
from analyst.llm import MockProvider
from analyst.llm.base import LLMError, Message
from analyst.memory import SessionStore


def app_client(make_sentinel, kb, kind="db_pool", provider=None, fail=False):
    return TestClient(create_app(Settings(), provider or MockProvider(), make_sentinel(kind, fail), kb))


def test_health(make_sentinel, kb):
    h = app_client(make_sentinel, kb).get("/health").json()
    assert h["status"] == "ok" and h["provider"] == "mock" and h["sentinel_reachable"] is True and h["knowledge_chunks"] > 5
    assert app_client(make_sentinel, kb, fail=True).get("/health").json()["sentinel_reachable"] is False


def test_analyze(make_sentinel, kb):
    r = app_client(make_sentinel, kb).post("/analyze", json={"anomaly_id": 7})
    assert r.status_code == 200
    body = r.json()
    assert body["severity"] == "high" and "connection pool" in body["root_cause"].lower()
    assert [t["name"] for t in body["trace"] if t["kind"] == "tool_call"][0] == "get_anomaly"


def test_analyze_validation_and_upstream_errors(make_sentinel, kb):
    c = app_client(make_sentinel, kb)
    assert c.post("/analyze", json={"anomaly_id": 0}).status_code == 422
    assert c.post("/analyze", json={}).status_code == 422

    class Broken:
        name = "broken"

        def generate(self, m, t):
            raise LLMError("quota exceeded")

    r = app_client(make_sentinel, kb, provider=Broken()).post("/analyze", json={"anomaly_id": 7})
    assert r.status_code == 502 and "quota exceeded" in r.json()["detail"]


def test_chat_sessions(make_sentinel, kb):
    c = app_client(make_sentinel, kb)
    r1 = c.post("/chat", json={"message": "what happened?", "anomaly_id": 7}).json()
    sid = r1["session_id"]
    assert sid and "connection pool" in r1["reply"].lower()
    r2 = c.post("/chat", json={"message": "how do I fix a bad deploy?", "session_id": sid}).json()
    assert r2["session_id"] == sid
    assert c.get("/health").json()["sessions"] == 1
    assert c.delete(f"/sessions/{sid}").status_code == 200
    assert c.delete(f"/sessions/{sid}").status_code == 404
    assert c.post("/chat", json={"message": ""}).status_code == 422


def test_chat_llm_failure_does_not_poison_session(make_sentinel, kb):
    class Flaky:
        name = "flaky"

        def generate(self, m, t):
            raise LLMError("down")

    c = app_client(make_sentinel, kb, provider=Flaky())
    assert c.post("/chat", json={"message": "hi", "session_id": "s1"}).status_code == 502
    assert c.get("/health").json()["sessions"] == 0


def test_knowledge_search_endpoint(make_sentinel, kb):
    hits = app_client(make_sentinel, kb).get("/knowledge/search", params={"q": "certificate expired", "k": 2}).json()
    assert 1 <= len(hits) <= 2 and "source" in hits[0]


# ---- session store ----
def test_session_store_lru_and_trim():
    s = SessionStore(max_sessions=2, max_messages=3)
    for sid in "abc":
        s.put(sid, [Message("user", sid)])
    assert len(s) == 2 and s.get("a") == []  # oldest evicted
    s.get("b")  # touch → b is most recent
    s.put("d", [Message("user", "d")])
    assert s.get("c") == [] and s.get("b")
    msgs = [Message("user", "1"), Message("assistant", "2"), Message("tool", "3"), Message("assistant", "4"), Message("user", "5")]
    s.put("t", msgs)
    assert [m.content for m in s.get("t")] == ["5"]  # trimmed history starts at a user turn
    assert s.delete("t") and not s.delete("t")
