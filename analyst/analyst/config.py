from __future__ import annotations

import os
from dataclasses import dataclass, field


@dataclass(frozen=True)
class Settings:
    provider: str = "mock"  # mock | gemini | ollama
    sentinel_url: str = "http://localhost:8080"
    gemini_api_key: str = field(default="", repr=False)
    gemini_model: str = "gemini-2.0-flash"
    gemini_base_url: str = "https://generativelanguage.googleapis.com"
    ollama_url: str = "http://localhost:11434"
    ollama_model: str = "llama3.1"
    max_steps: int = 6
    request_timeout: float = 60.0

    @classmethod
    def from_env(cls, env: dict[str, str] | None = None) -> "Settings":
        e = os.environ if env is None else env
        d = cls()
        return cls(
            provider=e.get("LLM_PROVIDER", d.provider).lower(),
            sentinel_url=e.get("SENTINEL_URL", d.sentinel_url).rstrip("/"),
            gemini_api_key=e.get("GEMINI_API_KEY", e.get("GOOGLE_API_KEY", "")),
            gemini_model=e.get("GEMINI_MODEL", d.gemini_model),
            gemini_base_url=e.get("GEMINI_BASE_URL", d.gemini_base_url).rstrip("/"),
            ollama_url=e.get("OLLAMA_URL", d.ollama_url).rstrip("/"),
            ollama_model=e.get("OLLAMA_MODEL", d.ollama_model),
            max_steps=int(e.get("AGENT_MAX_STEPS", d.max_steps)),
            request_timeout=float(e.get("LLM_TIMEOUT", d.request_timeout)),
        )
