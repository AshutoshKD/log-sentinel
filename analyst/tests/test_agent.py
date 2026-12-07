import json

import pytest

from analyst.agent import Agent, coerce_report, extract_json
from analyst.llm import MockProvider
from analyst.llm.base import LLMError, LLMResponse, ToolCall

REPORT = {"summary": "s", "root_cause": "rc", "severity": "high", "confidence": 0.8,
          "evidence": ["e"], "remediation": ["r"], "references": ["doc"]}


class Scripted:
    """Provider that replays a list of responses and records what it was shown."""
    name = "scripted"

    def __init__(self, *responses):
        self.responses, self.calls = list(responses), []

    def generate(self, messages, tools):
        self.calls.append((list(messages), list(tools)))
        r = self.responses.pop(0)
        if isinstance(r, Exception):
            raise r
        return r


def agent(provider, make_sentinel, kb, kind="db_pool", steps=6):
    return Agent(provider, make_sentinel(kind), kb, steps)


# ---- JSON extraction ----
def test_extract_json_variants():
    assert extract_json('{"a": 1}') == {"a": 1}
    assert extract_json('Sure!\n```json\n{"a": 2}\n```\nbye') == {"a": 2}
    assert extract_json('prefix {"a": 3} suffix') == {"a": 3}
    assert extract_json("no json here") is None
    assert extract_json("[1,2]") is None
    assert extract_json("{broken") is None


def test_coerce_report_is_forgiving():
    r = coerce_report({"summary": "x", "severity": "CRITICAL", "confidence": "7", "evidence": "one", "remediation": None})
    assert r.severity == "critical" and r.confidence == 1.0 and r.evidence == ["one"] and r.remediation == []
    r = coerce_report({"severity": "apocalyptic", "confidence": "n/a"})
    assert r.severity == "medium" and r.confidence == 0.5 and r.root_cause == "unknown"


# ---- full pipeline with the mock LLM ----
@pytest.mark.parametrize("kind,needle,doc", [
    ("db_pool", "connection pool", "runbook_db_connection_pool"),
    ("latency", "slow downstream", "runbook_latency_degradation"),
    ("bad_deploy", "deploy", "runbook_bad_deploy"),
    ("traffic_drop", "traffic", "runbook_traffic_drop"),
])
def test_mock_pipeline_diagnoses_each_incident(make_sentinel, kb, kind, needle, doc):
    rep = agent(MockProvider(), make_sentinel, kb, kind).analyze(7)
    assert needle in rep.root_cause.lower()
    assert rep.anomaly_id == 7 and rep.provider == "mock" and rep.severity == "high"
    assert doc in rep.references
    assert rep.evidence and rep.remediation and 0.5 < rep.confidence <= 0.95
    tools = [t.name for t in rep.trace if t.kind == "tool_call"]
    assert tools == ["get_anomaly", "search_knowledge", "get_logs"]


def test_mock_unknown_pattern_has_low_confidence(make_sentinel, kb):
    rep = agent(MockProvider(), make_sentinel, kb, "unknown").analyze(7)
    assert "unclassified" in rep.root_cause.lower() and rep.confidence < 0.6


def test_missing_anomaly_degrades_gracefully(make_sentinel, kb):
    rep = agent(MockProvider(), make_sentinel, kb, "db_pool").analyze(404)
    assert any(t.kind == "error" for t in rep.trace)
    assert rep.confidence <= 0.2


# ---- loop mechanics with a scripted provider ----
def test_tool_errors_are_fed_back_not_raised(make_sentinel, kb):
    p = Scripted(LLMResponse(tool_calls=[ToolCall("nope", {})]), LLMResponse(content=json.dumps(REPORT)))
    rep = agent(p, make_sentinel, kb).analyze(7)
    assert rep.root_cause == "rc" and rep.severity == "high"
    tool_msg = [m for m in p.calls[1][0] if m.role == "tool"][0]
    assert tool_msg.content.startswith("ERROR: ToolError") and "unknown tool" in tool_msg.content
    assert [t.kind for t in rep.trace if t.kind == "error"] == ["error"]


def test_fenced_json_and_reference_merging(make_sentinel, kb):
    p = Scripted(LLMResponse(tool_calls=[ToolCall("search_knowledge", {"query": "connection pool"})]),
                 LLMResponse(content="```json\n" + json.dumps(REPORT) + "\n```"))
    rep = agent(p, make_sentinel, kb).analyze(7)
    assert rep.references[0] == "doc" and "runbook_db_connection_pool" in rep.references


def test_step_budget_forces_final_answer(make_sentinel, kb):
    looping = LLMResponse(tool_calls=[ToolCall("get_metrics", {})])
    p = Scripted(looping, looping, LLMResponse(content=json.dumps(REPORT)))
    rep = agent(p, make_sentinel, kb, steps=2).analyze(7)
    assert rep.root_cause == "rc"
    final_messages, final_tools = p.calls[-1]
    assert final_tools == [] and "budget exhausted" in final_messages[-1].content
    assert len(p.calls) == 3


def test_invalid_json_gets_one_repair_attempt(make_sentinel, kb):
    p = Scripted(LLMResponse(content="I think it's the database."), LLMResponse(content=json.dumps(REPORT)))
    rep = agent(p, make_sentinel, kb).analyze(7)
    assert rep.root_cause == "rc"
    assert "not valid JSON" in p.calls[1][0][-1].content


def test_unrecoverable_output_falls_back(make_sentinel, kb):
    p = Scripted(LLMResponse(content="blah"), LLMResponse(content="still blah"))
    rep = agent(p, make_sentinel, kb).analyze(7)
    assert rep.root_cause == "unparsed model output" and rep.confidence == 0.1 and "still blah" in rep.summary


def test_provider_failure_propagates(make_sentinel, kb):
    with pytest.raises(LLMError):
        agent(Scripted(LLMError("quota")), make_sentinel, kb).analyze(7)


# ---- chat ----
def test_chat_with_anomaly_context_uses_tools(make_sentinel, kb):
    a = agent(MockProvider(), make_sentinel, kb)
    reply, msgs, trace = a.chat([], "What happened?", anomaly_id=7)
    assert "connection pool" in reply.lower()
    assert msgs[0].role == "user" and "anomaly_id=7" in msgs[0].content
    assert any(t.name == "get_anomaly" for t in trace)


def test_chat_free_question_uses_knowledge_base(make_sentinel, kb):
    reply, _, trace = agent(MockProvider(), make_sentinel, kb).chat([], "How do I handle a bad deploy rollback?")
    assert "knowledge base" in reply.lower() and any(t.name == "search_knowledge" for t in trace)


def test_chat_recent_incidents(make_sentinel, kb):
    reply, _, _ = agent(MockProvider(), make_sentinel, kb).chat([], "show me the recent incidents")
    assert "#7" in reply
    reply, _, _ = Agent(MockProvider(), make_sentinel(None), kb).chat([], "any recent incidents?")
    assert "No incidents" in reply


def test_chat_history_is_passed_back(make_sentinel, kb):
    p = Scripted(LLMResponse(content="one"), LLMResponse(content="two"))
    a = agent(p, make_sentinel, kb)
    _, hist, _ = a.chat([], "first")
    _, hist2, _ = a.chat(hist, "second")
    sent = [m.content for m in p.calls[1][0]]
    assert "first" in sent and "one" in sent and sent[-1] == "second"
    assert [m.role for m in hist2] == ["user", "assistant", "user", "assistant"]
