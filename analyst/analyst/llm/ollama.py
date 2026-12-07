"""Local Ollama provider (/api/chat with tool calling)."""
from __future__ import annotations

import json
from typing import Any

import httpx

from .base import LLMError, LLMResponse, Message, ToolCall, ToolSpec


def to_ollama_messages(messages: list[Message]) -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    for m in messages:
        d: dict[str, Any] = {"role": m.role, "content": m.content}
        if m.role == "assistant" and m.tool_calls:
            d["tool_calls"] = [{"function": {"name": c.name, "arguments": c.args}} for c in m.tool_calls]
        if m.role == "tool":
            d["tool_name"] = m.tool_name
        out.append(d)
    return out


class OllamaProvider:
    name = "ollama"

    def __init__(self, base_url: str = "http://localhost:11434", model: str = "llama3.1",
                 client: httpx.Client | None = None, timeout: float = 120.0):
        self.base_url, self.model = base_url.rstrip("/"), model
        self._client = client or httpx.Client(timeout=timeout)

    def generate(self, messages: list[Message], tools: list[ToolSpec]) -> LLMResponse:
        body: dict[str, Any] = {"model": self.model, "messages": to_ollama_messages(messages),
                                "stream": False, "options": {"temperature": 0.2}}
        if tools:
            body["tools"] = [{"type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.parameters}} for t in tools]
        try:
            r = self._client.post(f"{self.base_url}/api/chat", json=body)
        except httpx.HTTPError as e:
            raise LLMError(f"ollama unreachable at {self.base_url}: {e}") from e
        if r.status_code != 200:
            raise LLMError(f"ollama request failed: HTTP {r.status_code}: {r.text[:300]}")
        try:
            msg = r.json()["message"]
        except (ValueError, KeyError) as e:
            raise LLMError(f"ollama returned unexpected payload: {r.text[:200]}") from e
        calls = []
        for i, c in enumerate(msg.get("tool_calls") or []):
            fn = c.get("function", {})
            args = fn.get("arguments") or {}
            if isinstance(args, str):  # some models return JSON strings
                try:
                    args = json.loads(args)
                except ValueError:
                    args = {}
            calls.append(ToolCall(name=fn.get("name", ""), args=args, id=f"call_{i}"))
        return LLMResponse(content=msg.get("content") or "", tool_calls=calls)
