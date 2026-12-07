import json

import httpx
import pytest

from analyst.llm import GeminiProvider, MockProvider, OllamaProvider, build_provider
from analyst.llm.base import LLMError, Message, ToolCall, ToolSpec
from analyst.llm.gemini import to_gemini_contents
from analyst.llm.ollama import to_ollama_messages
from analyst.config import Settings

TOOLS = [ToolSpec("get_logs", "search logs", {"type": "object", "properties": {"q": {"type": "string"}}, "required": []})]
CONVO = [
    Message("system", "be helpful"),
    Message("user", "hi"),
    Message("assistant", "", [ToolCall("get_logs", {"q": "x"})]),
    Message("tool", '{"n":1}', tool_name="get_logs"),
    Message("tool", '{"n":2}', tool_name="get_logs"),
]


def client(handler):
    return httpx.Client(transport=httpx.MockTransport(handler))


# ---------------- Gemini ----------------
def test_gemini_message_conversion():
    system, contents = to_gemini_contents(CONVO)
    assert system == "be helpful"
    assert [c["role"] for c in contents] == ["user", "model", "user"]
    assert contents[1]["parts"][0]["functionCall"] == {"name": "get_logs", "args": {"q": "x"}}
    assert len(contents[2]["parts"]) == 2  # consecutive tool results merged
    assert contents[2]["parts"][0]["functionResponse"]["name"] == "get_logs"


def test_gemini_request_and_parse():
    seen = {}

    def h(req: httpx.Request):
        seen["url"], seen["key"], seen["body"] = str(req.url), req.headers["x-goog-api-key"], json.loads(req.content)
        return httpx.Response(200, json={"candidates": [{"content": {"parts": [
            {"text": "thinking"}, {"functionCall": {"name": "get_logs", "args": {"q": "err"}}}]}}]})

    p = GeminiProvider("KEY", "gemini-test", "https://example.test", client=client(h))
    r = p.generate(CONVO, TOOLS)
    assert seen["url"] == "https://example.test/v1beta/models/gemini-test:generateContent"
    assert seen["key"] == "KEY" and "key=" not in seen["url"]  # key travels in a header, never the URL
    assert seen["body"]["tools"][0]["functionDeclarations"][0]["name"] == "get_logs"
    assert seen["body"]["systemInstruction"]["parts"][0]["text"] == "be helpful"
    assert r.content == "thinking" and r.tool_calls[0].name == "get_logs" and r.tool_calls[0].args == {"q": "err"}


def test_gemini_retries_then_succeeds():
    calls, sleeps = [], []

    def h(req):
        calls.append(1)
        return httpx.Response(503, text="busy") if len(calls) < 3 else httpx.Response(200, json={"candidates": [{"content": {"parts": [{"text": "ok"}]}}]})

    p = GeminiProvider("K", client=client(h), sleep=sleeps.append)
    assert p.generate([Message("user", "x")], []).content == "ok"
    assert len(calls) == 3 and sleeps == [1, 2]


def test_gemini_gives_up_and_fails_fast_on_4xx():
    p = GeminiProvider("K", client=client(lambda r: httpx.Response(503, text="x")), max_retries=1, sleep=lambda s: None)
    with pytest.raises(LLMError, match="after retries"):
        p.generate([Message("user", "x")], [])
    calls = []
    p = GeminiProvider("K", client=client(lambda r: (calls.append(1), httpx.Response(400, text="bad"))[1]), sleep=lambda s: None)
    with pytest.raises(LLMError, match="HTTP 400"):
        p.generate([Message("user", "x")], [])
    assert len(calls) == 1


def test_gemini_error_paths():
    with pytest.raises(LLMError, match="GEMINI_API_KEY"):
        GeminiProvider("")
    blocked = GeminiProvider("K", client=client(lambda r: httpx.Response(200, json={"promptFeedback": {"blockReason": "SAFETY"}})))
    with pytest.raises(LLMError, match="SAFETY"):
        blocked.generate([Message("user", "x")], [])
    bad = GeminiProvider("K", client=client(lambda r: httpx.Response(200, text="not json")))
    with pytest.raises(LLMError, match="invalid JSON"):
        bad.generate([Message("user", "x")], [])

    def boom(r):
        raise httpx.ConnectError("down")

    down = GeminiProvider("K", client=client(boom), max_retries=1, sleep=lambda s: None)
    with pytest.raises(LLMError, match="transport"):
        down.generate([Message("user", "x")], [])


# ---------------- Ollama ----------------
def test_ollama_conversion_and_parse():
    msgs = to_ollama_messages(CONVO)
    assert msgs[2]["tool_calls"][0]["function"]["arguments"] == {"q": "x"}
    assert msgs[3]["tool_name"] == "get_logs"
    seen = {}

    def h(req):
        seen["body"] = json.loads(req.content)
        return httpx.Response(200, json={"message": {"content": "", "tool_calls": [
            {"function": {"name": "get_logs", "arguments": {"q": "a"}}},
            {"function": {"name": "get_logs", "arguments": '{"q": "b"}'}},
            {"function": {"name": "get_logs", "arguments": "garbage"}}]}})

    r = OllamaProvider("http://o", "m", client=client(h)).generate(CONVO, TOOLS)
    assert seen["body"]["stream"] is False and seen["body"]["tools"][0]["function"]["name"] == "get_logs"
    assert [c.args for c in r.tool_calls] == [{"q": "a"}, {"q": "b"}, {}]


def test_ollama_errors():
    with pytest.raises(LLMError, match="HTTP 500"):
        OllamaProvider(client=client(lambda r: httpx.Response(500, text="x"))).generate([Message("user", "x")], [])
    with pytest.raises(LLMError, match="unexpected payload"):
        OllamaProvider(client=client(lambda r: httpx.Response(200, json={"oops": 1}))).generate([Message("user", "x")], [])

    def boom(r):
        raise httpx.ConnectError("down")

    with pytest.raises(LLMError, match="unreachable"):
        OllamaProvider(client=client(boom)).generate([Message("user", "x")], [])


# ---------------- factory ----------------
def test_build_provider():
    assert isinstance(build_provider(Settings(provider="mock")), MockProvider)
    assert isinstance(build_provider(Settings(provider="gemini", gemini_api_key="k")), GeminiProvider)
    assert isinstance(build_provider(Settings(provider="ollama")), OllamaProvider)
    with pytest.raises(LLMError, match="unknown"):
        build_provider(Settings(provider="skynet"))
    with pytest.raises(LLMError, match="GEMINI_API_KEY"):
        build_provider(Settings(provider="gemini"))


def test_settings_from_env():
    s = Settings.from_env({"LLM_PROVIDER": "GEMINI", "GEMINI_API_KEY": "abc", "SENTINEL_URL": "http://x:1/", "AGENT_MAX_STEPS": "3"})
    assert (s.provider, s.gemini_api_key, s.sentinel_url, s.max_steps) == ("gemini", "abc", "http://x:1", 3)
    assert "abc" not in repr(s)  # secrets stay out of logs
    assert Settings.from_env({}).provider == "mock"
