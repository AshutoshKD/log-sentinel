"""Tool-using agent loop with structured output, repair and graceful degradation."""
from __future__ import annotations

import json
import re
from typing import Any

from pydantic import ValidationError

from .llm.base import LLMProvider, Message
from .models import AnalysisReport, TraceStep
from .rag import HybridRetriever
from .sentinel_client import SentinelClient
from .tools import ToolRegistry

ANALYZE_SYSTEM = """You are Sentinel Analyst, an SRE assistant that investigates log anomalies detected by a streaming ML system.
Investigate with the tools: fetch the anomaly, compare against baselines, search raw logs and consult the runbook knowledge base.
Ground every claim in tool output; do not invent log lines or numbers. If evidence is weak, say so and lower your confidence."""

ANALYZE_USER = """Investigate anomaly_id={id}.
When finished, respond with a single JSON object (no prose, no markdown fences) with exactly these keys:
summary (string), root_cause (string), severity (one of low|medium|high|critical), confidence (number 0-1),
evidence (array of strings), remediation (array of short imperative steps), references (array of knowledge-base document names)."""

CHAT_SYSTEM = """You are Sentinel Analyst, a helpful SRE assistant embedded in a log-monitoring dashboard.
Answer questions about incidents using the tools; be concise, cite evidence from tool output, and say when you do not know."""


def extract_json(text: str) -> dict[str, Any] | None:
    """Pull a JSON object out of a model reply (handles ```json fences and surrounding prose)."""
    text = text.strip()
    fence = re.search(r"```(?:json)?\s*(\{.*?\})\s*```", text, re.S)
    candidates = [fence.group(1)] if fence else []
    start = text.find("{")
    if start != -1:
        candidates.append(text[start: text.rfind("}") + 1])
    for c in candidates:
        try:
            obj = json.loads(c)
            if isinstance(obj, dict):
                return obj
        except ValueError:
            continue
    return None


def _as_list(v: Any) -> list[str]:
    if v is None:
        return []
    if isinstance(v, str):
        return [v]
    return [str(x) for x in v]


def coerce_report(obj: dict[str, Any]) -> AnalysisReport:
    sev = str(obj.get("severity", "medium")).lower()
    if sev not in ("low", "medium", "high", "critical"):
        sev = "medium"
    try:
        conf = float(obj.get("confidence", 0.5))
    except (TypeError, ValueError):
        conf = 0.5
    return AnalysisReport(
        summary=str(obj.get("summary") or obj.get("root_cause") or "No summary provided."),
        root_cause=str(obj.get("root_cause") or "unknown"),
        severity=sev, confidence=max(0.0, min(1.0, conf)),
        evidence=_as_list(obj.get("evidence")), remediation=_as_list(obj.get("remediation")),
        references=_as_list(obj.get("references")),
    )


class Agent:
    def __init__(self, provider: LLMProvider, sentinel: SentinelClient, kb: HybridRetriever, max_steps: int = 6):
        self.provider, self.sentinel, self.kb, self.max_steps = provider, sentinel, kb, max_steps

    # ---- core loop ----
    def _run(self, messages: list[Message], tools: ToolRegistry, trace: list[TraceStep]) -> str:
        specs = tools.specs()
        for _ in range(self.max_steps):
            resp = self.provider.generate(messages, specs)
            messages.append(Message("assistant", resp.content, resp.tool_calls))
            if not resp.tool_calls:
                trace.append(TraceStep(kind="model", detail=resp.content[:300]))
                return resp.content
            for c in resp.tool_calls:
                trace.append(TraceStep(kind="tool_call", name=c.name, detail=json.dumps(c.args)[:300]))
                try:
                    result = tools.call(c.name, c.args)
                    trace.append(TraceStep(kind="tool_result", name=c.name, detail=result[:300]))
                except Exception as e:  # tool failures are fed back to the model, not fatal
                    result = f"ERROR: {type(e).__name__}: {e}"
                    trace.append(TraceStep(kind="error", name=c.name, detail=result[:300]))
                messages.append(Message("tool", result, tool_name=c.name))
        # step budget exhausted → force an answer
        messages.append(Message("user", "Tool budget exhausted. Give your final answer now, without calling tools."))
        resp = self.provider.generate(messages, [])
        messages.append(Message("assistant", resp.content))
        trace.append(TraceStep(kind="model", detail="(forced final) " + resp.content[:300]))
        return resp.content

    # ---- public API ----
    def analyze(self, anomaly_id: int) -> AnalysisReport:
        tools = ToolRegistry(self.sentinel, self.kb)
        trace: list[TraceStep] = []
        messages = [Message("system", ANALYZE_SYSTEM), Message("user", ANALYZE_USER.format(id=anomaly_id))]
        text = self._run(messages, tools, trace)
        obj = extract_json(text)
        if obj is None:  # one repair attempt
            messages.append(Message("user", "That was not valid JSON. Reply again with ONLY the JSON object."))
            text = self.provider.generate(messages, []).content
            trace.append(TraceStep(kind="model", detail="(repair) " + text[:300]))
            obj = extract_json(text)
        try:
            report = coerce_report(obj) if obj else None
        except ValidationError:
            report = None
        if report is None:
            report = AnalysisReport(summary=text.strip()[:500] or "Model returned no analysis.", root_cause="unparsed model output",
                                    severity="medium", confidence=0.1)
        report.anomaly_id = anomaly_id
        report.provider = self.provider.name
        report.trace = trace
        for ref in tools.references:  # always cite what was actually consulted
            if ref not in report.references:
                report.references.append(ref)
        return report

    def chat(self, history: list[Message], text: str, anomaly_id: int | None = None) -> tuple[str, list[Message], list[TraceStep]]:
        tools = ToolRegistry(self.sentinel, self.kb)
        trace: list[TraceStep] = []
        user_text = f"(Context: the user is looking at anomaly_id={anomaly_id}.)\n{text}" if anomaly_id is not None else text
        convo = [Message("system", CHAT_SYSTEM), *history, Message("user", user_text)]
        reply = self._run(convo, tools, trace)
        return reply, convo[1:], trace
