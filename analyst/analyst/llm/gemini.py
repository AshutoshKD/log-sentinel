"""Google Gemini provider over the public REST API (function calling)."""
from __future__ import annotations

import time
from typing import Any, Callable

import httpx

from .base import LLMError, LLMProvider, LLMResponse, Message, ToolCall, ToolSpec

RETRYABLE = {429, 500, 502, 503, 504}


def to_gemini_contents(messages: list[Message]) -> tuple[str, list[dict[str, Any]]]:
    """Convert neutral messages to (system_instruction, contents)."""
    system = "\n\n".join(m.content for m in messages if m.role == "system")
    contents: list[dict[str, Any]] = []
    for m in messages:
        if m.role == "system":
            continue
        if m.role == "user":
            contents.append({"role": "user", "parts": [{"text": m.content}]})
        elif m.role == "assistant":
            parts: list[dict[str, Any]] = []
            if m.content:
                parts.append({"text": m.content})
            parts += [{"functionCall": {"name": c.name, "args": c.args}} for c in m.tool_calls]
            contents.append({"role": "model", "parts": parts or [{"text": ""}]})
        elif m.role == "tool":
            part = {"functionResponse": {"name": m.tool_name, "response": {"result": m.content}}}
            # consecutive tool results must share one user turn
            if contents and contents[-1]["role"] == "user" and "functionResponse" in contents[-1]["parts"][0]:
                contents[-1]["parts"].append(part)
            else:
                contents.append({"role": "user", "parts": [part]})
    return system, contents


class GeminiProvider:
    name = "gemini"

    def __init__(
        self,
        api_key: str,
        model: str = "gemini-2.0-flash",
        base_url: str = "https://generativelanguage.googleapis.com",
        client: httpx.Client | None = None,
        timeout: float = 60.0,
        max_retries: int = 3,
        sleep: Callable[[float], None] = time.sleep,
    ):
        if not api_key:
            raise LLMError("GEMINI_API_KEY is not set")
        self.model, self.base_url = model, base_url.rstrip("/")
        self._key = api_key
        self._client = client or httpx.Client(timeout=timeout)
        self._retries, self._sleep = max_retries, sleep

    def generate(self, messages: list[Message], tools: list[ToolSpec]) -> LLMResponse:
        system, contents = to_gemini_contents(messages)
        body: dict[str, Any] = {"contents": contents, "generationConfig": {"temperature": 0.2}}
        if system:
            body["systemInstruction"] = {"parts": [{"text": system}]}
        if tools:
            body["tools"] = [{"functionDeclarations": [
                {"name": t.name, "description": t.description, "parameters": t.parameters} for t in tools
            ]}]
        url = f"{self.base_url}/v1beta/models/{self.model}:generateContent"
        data = self._post(url, body)
        return self._parse(data)

    def _post(self, url: str, body: dict[str, Any]) -> dict[str, Any]:
        last = ""
        for attempt in range(self._retries + 1):
            try:
                r = self._client.post(url, json=body, headers={"x-goog-api-key": self._key})
            except httpx.HTTPError as e:
                last = f"transport error: {e}"
            else:
                if r.status_code == 200:
                    try:
                        return r.json()
                    except ValueError as e:
                        raise LLMError(f"gemini returned invalid JSON: {e}") from e
                last = f"HTTP {r.status_code}: {r.text[:300]}"
                if r.status_code not in RETRYABLE:
                    raise LLMError(f"gemini request failed: {last}")
            if attempt < self._retries:
                self._sleep(min(2 ** attempt, 8))
        raise LLMError(f"gemini request failed after retries: {last}")

    @staticmethod
    def _parse(data: dict[str, Any]) -> LLMResponse:
        cands = data.get("candidates") or []
        if not cands:
            reason = (data.get("promptFeedback") or {}).get("blockReason", "no candidates")
            raise LLMError(f"gemini returned no candidates ({reason})")
        parts = (cands[0].get("content") or {}).get("parts") or []
        text = "".join(p["text"] for p in parts if "text" in p)
        calls = [
            ToolCall(name=p["functionCall"]["name"], args=dict(p["functionCall"].get("args") or {}), id=f"call_{i}")
            for i, p in enumerate(x for x in parts if "functionCall" in x)
        ]
        return LLMResponse(content=text, tool_calls=calls)


_: type[LLMProvider] = GeminiProvider  # structural-typing sanity check
