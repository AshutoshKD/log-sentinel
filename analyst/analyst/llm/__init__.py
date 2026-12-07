from __future__ import annotations

from ..config import Settings
from .base import LLMError, LLMProvider, LLMResponse, Message, ToolCall, ToolSpec
from .gemini import GeminiProvider
from .mock import MockProvider
from .ollama import OllamaProvider


def build_provider(s: Settings) -> LLMProvider:
    if s.provider == "mock":
        return MockProvider()
    if s.provider == "gemini":
        return GeminiProvider(s.gemini_api_key, s.gemini_model, s.gemini_base_url, timeout=s.request_timeout)
    if s.provider == "ollama":
        return OllamaProvider(s.ollama_url, s.ollama_model, timeout=max(s.request_timeout, 120.0))
    raise LLMError(f"unknown LLM_PROVIDER '{s.provider}' (expected mock | gemini | ollama)")


__all__ = ["build_provider", "LLMError", "LLMProvider", "LLMResponse", "Message", "ToolCall", "ToolSpec",
           "GeminiProvider", "MockProvider", "OllamaProvider"]
