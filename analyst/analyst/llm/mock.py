"""Deterministic, offline stand-in for an LLM.

It is *not* a canned string: it drives the same tool-calling protocol a real model would
(get_anomaly → search_knowledge → get_logs → final answer) and derives its conclusions from
the tool results it receives, so the whole agent pipeline can be exercised and tested offline.
"""
from __future__ import annotations

import json
import re
from typing import Any

from .base import LLMResponse, Message, ToolCall, ToolSpec

CAUSES: dict[str, dict[str, Any]] = {
    "db_pool": {
        "root_cause": "Database connection pool exhaustion on db-primary",
        "remediation": [
            "Inspect active vs. waiting connections on db-primary and kill long-running blockers",
            "Roll back any recent deploy or config change that touched pool size or connection handling",
            "Temporarily raise the pool size / shed non-critical traffic",
            "Add alerting on pool utilisation above 80%",
        ],
    },
    "latency": {
        "root_cause": "Slow downstream dependency (payment-gateway) degrading response times",
        "remediation": [
            "Check the downstream vendor status and per-dependency latency",
            "Enable circuit breakers and tighten timeouts; fail over to a secondary gateway",
            "Scale out if the service is CPU-bound",
        ],
    },
    "bad_deploy": {
        "root_cause": "Regression introduced by a recent deploy (new exception types appeared)",
        "remediation": [
            "Correlate the start time with the deploy timeline and roll back the release",
            "Capture a failing payload and add a regression test",
            "Adopt canary releases and schema contract tests",
        ],
    },
    "traffic_drop": {
        "root_cause": "Upstream/load-balancer outage causing a collapse in traffic",
        "remediation": [
            "Verify the logging pipeline itself is healthy",
            "Check load balancer health checks, TLS certificates and DNS",
            "Fail over to a secondary region if the outage is confirmed",
        ],
    },
    "unknown": {
        "root_cause": "Unclassified statistical anomaly in log behaviour",
        "remediation": ["Compare against recent deploys and infrastructure changes", "Gather more logs around the window"],
    },
}


def classify(anomaly: dict[str, Any]) -> str:
    text = " ".join(anomaly.get("new_templates", []) + [t["template"] for t in anomaly.get("top_templates", [])]
                    + [l["msg"] for l in anomaly.get("sample_logs", [])]).lower()
    metrics = {m["metric"]: m for m in anomaly.get("deviating_metrics", [])}
    if "no healthy upstream" in text or (metrics.get("count", {}).get("z", 0) < -4):
        return "traffic_drop"
    if "exception" in text or "deserialization" in text or any(
            k in text for k in ("traceback", "panic")):
        return "bad_deploy"
    if "pool exhausted" in text or "acquire database connection" in text:
        return "db_pool"
    if "slow response" in text or any(m in metrics and metrics[m]["z"] > 4 for m in ("mean_latency", "p95_latency")):
        return "latency"
    if anomaly.get("new_templates"):
        return "bad_deploy"
    return "unknown"


def _last_tool_result(messages: list[Message], name: str) -> Any:
    for m in reversed(messages):
        if m.role == "tool" and m.tool_name == name:
            try:
                return json.loads(m.content)
            except ValueError:
                return None
    return None


def _confidence(anomaly: dict[str, Any], cause: str) -> float:
    base = 0.45 if cause == "unknown" else 0.7
    base += min(len(anomaly.get("deviating_metrics", [])), 3) * 0.05
    base += 0.05 if anomaly.get("new_templates") else 0.0
    return round(min(base, 0.95), 2)


class MockProvider:
    name = "mock"

    def generate(self, messages: list[Message], tools: list[ToolSpec]) -> LLMResponse:
        last_user = max((i for i, m in enumerate(messages) if m.role == "user"), default=-1)
        question = messages[last_user].content if last_user >= 0 else ""
        turn = messages[last_user + 1:]
        called = {m.tool_name for m in turn if m.role == "tool"}
        available = {t.name for t in tools}
        json_mode = "single JSON object" in question
        am = re.search(r"anomaly_id\s*=\s*(\d+)", question)
        anomaly_id = int(am.group(1)) if am else None

        def call(name: str, **args: Any) -> LLMResponse:
            return LLMResponse(tool_calls=[ToolCall(name, args, id=f"mock_{len(turn)}")])

        if anomaly_id is not None:
            if "get_anomaly" in available and "get_anomaly" not in called:
                return call("get_anomaly", anomaly_id=anomaly_id)
            anomaly = _last_tool_result(turn, "get_anomaly")
            if anomaly and "search_knowledge" in available and "search_knowledge" not in called:
                parts = anomaly.get("new_templates", []) + [t["template"] for t in anomaly.get("top_templates", [])[:2]]
                parts += [m["metric"].replace("_", " ") for m in anomaly.get("deviating_metrics", [])[:2]]
                return call("search_knowledge", query=" ".join(parts) or "incident triage", k=3)
            if anomaly and "get_logs" in available and "get_logs" not in called and anomaly.get("start_ts"):
                return call("get_logs", start=anomaly["start_ts"], end=anomaly["end_ts"], level="error", limit=5)
            return LLMResponse(content=self._final(anomaly, turn, json_mode))

        # free-form question
        wants_recent = re.search(r"\b(recent|latest|last|incidents|anomal)", question.lower())
        if wants_recent and "get_recent_anomalies" in available and "get_recent_anomalies" not in called:
            return call("get_recent_anomalies", limit=5)
        if "search_knowledge" in available and "search_knowledge" not in called:
            return call("search_knowledge", query=question, k=2)
        return LLMResponse(content=self._answer(question, turn))

    # ---- final answers ----
    def _final(self, anomaly: dict[str, Any] | None, turn: list[Message], json_mode: bool) -> str:
        if not anomaly:
            body = {"summary": "Could not retrieve anomaly details.", "root_cause": "unknown", "severity": "medium",
                    "confidence": 0.1, "evidence": [], "remediation": ["Retry once the sentinel API is reachable"], "references": []}
            return json.dumps(body)
        cause = classify(anomaly)
        info = CAUSES[cause]
        evidence = [f"{m['metric']} = {m['value']} (baseline {m['baseline']}, z={m['z']})" for m in anomaly.get("deviating_metrics", [])]
        evidence += [f"new log template: {t}" for t in anomaly.get("new_templates", [])[:3]]
        evidence += [f"{t['template']} ×{t['count']} (baseline {t['baseline_per_window']}/window)"
                     for t in anomaly.get("top_templates", [])[:2]]
        search = _last_tool_result(turn, "search_knowledge") or []
        refs = sorted({s["source"].split(" › ")[0] for s in search if isinstance(s, dict) and "source" in s})
        body = {
            "summary": f"{anomaly['severity'].capitalize()} incident #{anomaly['id']} lasting {anomaly['windows']} window(s): {info['root_cause'].lower()}.",
            "root_cause": info["root_cause"], "severity": anomaly["severity"], "confidence": _confidence(anomaly, cause),
            "evidence": evidence, "remediation": info["remediation"], "references": refs,
        }
        if json_mode:
            return json.dumps(body)
        steps = "; ".join(f"{i + 1}) {s}" for i, s in enumerate(info["remediation"][:3]))
        return f"{body['summary']} Evidence: {'; '.join(evidence[:3])}. Suggested next steps: {steps}."

    def _answer(self, question: str, turn: list[Message]) -> str:
        recent = _last_tool_result(turn, "get_recent_anomalies")
        search = _last_tool_result(turn, "search_knowledge") or []
        out: list[str] = []
        if recent:
            out.append("Recent incidents: " + "; ".join(
                f"#{a['id']} {a['severity']} ({a['top_metric'] or 'n/a'})" for a in recent[:5]) + ".")
        elif recent == []:
            out.append("No incidents have been detected yet.")
        if search:
            top = search[0]
            text = re.sub(r"\s+", " ", top["text"]).strip()
            out.append(f"From the knowledge base ({top['source']}): {text[:420]}")
        return " ".join(out) or "I could not find anything relevant to that question."
