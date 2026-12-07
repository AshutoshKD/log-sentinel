"""Tools the agent can call. Each returns compact JSON-serialisable data (LLM context is expensive)."""
from __future__ import annotations

import datetime as dt
import json
from dataclasses import dataclass
from typing import Any, Callable

from .llm.base import ToolSpec
from .rag import HybridRetriever
from .sentinel_client import SentinelClient

MAX_RESULT_CHARS = 6000


class ToolError(ValueError):
    pass


def _iso(ts: float) -> str:
    return dt.datetime.fromtimestamp(ts, dt.timezone.utc).strftime("%H:%M:%S")


def _compact_log(l: dict[str, Any]) -> dict[str, Any]:
    return {"t": _iso(l["ts"]), "lvl": l["level"], "svc": l.get("service", ""), "msg": l["message"][:200]}


@dataclass
class Tool:
    spec: ToolSpec
    fn: Callable[..., Any]


class ToolRegistry:
    def __init__(self, sentinel: SentinelClient, kb: HybridRetriever):
        self.sentinel, self.kb = sentinel, kb
        self._tools: dict[str, Tool] = {}
        self._register()
        self.references: list[str] = []  # KB docs consulted (for citations)

    def specs(self) -> list[ToolSpec]:
        return [t.spec for t in self._tools.values()]

    def names(self) -> list[str]:
        return list(self._tools)

    def call(self, name: str, args: dict[str, Any]) -> str:
        tool = self._tools.get(name)
        if tool is None:
            raise ToolError(f"unknown tool '{name}'. Available: {', '.join(self._tools)}")
        props = tool.spec.parameters.get("properties", {})
        for req in tool.spec.parameters.get("required", []):
            if req not in args:
                raise ToolError(f"missing required argument '{req}' for {name}")
        clean: dict[str, Any] = {}
        for k, v in args.items():
            if k not in props:
                continue  # ignore hallucinated args
            typ = props[k].get("type")
            try:
                clean[k] = int(v) if typ == "integer" else float(v) if typ == "number" else str(v) if typ == "string" else v
            except (TypeError, ValueError) as e:
                raise ToolError(f"argument '{k}' must be {typ}") from e
        out = json.dumps(tool.fn(**clean), default=str, ensure_ascii=False)
        if len(out) > MAX_RESULT_CHARS:
            out = out[:MAX_RESULT_CHARS] + '…[truncated]'
        return out

    # ---- tool definitions ----
    def _register(self) -> None:
        def add(name: str, desc: str, props: dict[str, Any], required: list[str], fn: Callable[..., Any]) -> None:
            self._tools[name] = Tool(ToolSpec(name, desc, {"type": "object", "properties": props, "required": required}), fn)

        add("get_anomaly",
            "Fetch full details of one anomaly/incident: time range, severity, which metrics deviated (with baseline and z-score), "
            "new log templates, the most over-represented templates vs. baseline, and sample error/warn logs.",
            {"anomaly_id": {"type": "integer", "description": "Incident id"}}, ["anomaly_id"], self._get_anomaly)
        add("get_recent_anomalies", "List the most recent incidents (newest first) with severity and time range.",
            {"limit": {"type": "integer", "description": "Max items (default 5)"}}, [], self._recent)
        add("get_logs", "Search raw logs. Filter by unix-time range, level (debug|info|warn|error) and a substring.",
            {"start": {"type": "number"}, "end": {"type": "number"},
             "level": {"type": "string", "description": "debug|info|warn|error"},
             "query": {"type": "string", "description": "case-insensitive substring"},
             "limit": {"type": "integer"}}, [], self._logs)
        add("get_metrics", "Recent per-window metrics (count, error_rate, latency ...) with anomaly scores, oldest first.",
            {"limit": {"type": "integer", "description": "Number of windows (default 12)"}}, [], self._metrics)
        add("search_knowledge",
            "Search the runbooks and past-incident knowledge base. Use symptoms, log template text or suspected causes as the query.",
            {"query": {"type": "string"}, "k": {"type": "integer", "description": "Results (default 3)"}}, ["query"], self._search)

    def _get_anomaly(self, anomaly_id: int) -> dict[str, Any]:
        a = self.sentinel.anomaly(anomaly_id, limit=25)
        return {
            "id": a["id"], "start": _iso(a["start"]), "end": _iso(a["end"]), "start_ts": a["start"], "end_ts": a["end"],
            "windows": a["windows"], "severity": a["severity"], "peak_score": round(a["peak_score"], 2),
            "components": {k: round(v, 2) for k, v in a["components"].items()},
            "deviating_metrics": [{"metric": c["feature"], "value": round(c["value"], 3),
                                   "baseline": round(c["baseline"], 3), "z": round(c["z"], 1)} for c in a["contributions"]],
            "new_templates": [t["template"] for t in a["new_templates"]],
            "top_templates": [{"template": t["template"], "count": t["count"],
                               "baseline_per_window": round(t["baseline_per_window"], 1)} for t in a["top_templates"][:6]],
            "sample_logs": [_compact_log(l) for l in a["logs"][:15]],
        }

    def _recent(self, limit: int = 5) -> list[dict[str, Any]]:
        return [{"id": a["id"], "start": _iso(a["start"]), "severity": a["severity"], "windows": a["windows"],
                 "peak_score": round(a["peak_score"], 2), "new_templates": [t["template"] for t in a["new_templates"]],
                 "top_metric": (a["contributions"][0]["feature"] if a["contributions"] else None)}
                for a in self.sentinel.anomalies()[: max(1, min(limit, 20))]]

    def _logs(self, start: float | None = None, end: float | None = None, level: str | None = None,
              query: str | None = None, limit: int = 20) -> list[dict[str, Any]]:
        if level is not None and level not in {"debug", "info", "warn", "error"}:
            raise ToolError("level must be one of debug|info|warn|error")
        return [_compact_log(l) for l in self.sentinel.logs(start, end, level, query, max(1, min(limit, 50)))]

    def _metrics(self, limit: int = 12) -> list[dict[str, Any]]:
        out = []
        for w in self.sentinel.windows(max(1, min(limit, 60))):
            v = w.get("verdict") or {}
            out.append({"t": _iso(w["start"]), **{k: round(x, 3) for k, x in w["features"].items()},
                        "score": round(v["score"], 2) if v else None, "anomaly": bool(v.get("is_anomaly"))})
        return out

    def _search(self, query: str, k: int = 3) -> list[dict[str, Any]]:
        hits = self.kb.search(query, max(1, min(k, 6)))
        for h in hits:
            if h.doc not in self.references:
                self.references.append(h.doc)
        return [{"source": h.ref, "score": h.score, "text": h.text[:900]} for h in hits]
