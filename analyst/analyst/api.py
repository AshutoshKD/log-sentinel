"""FastAPI app: /analyze, /chat, /knowledge/search, /health."""
from __future__ import annotations

import uuid

from fastapi import FastAPI, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from pydantic import BaseModel, Field

from .agent import Agent
from .config import Settings
from .llm import LLMError, LLMProvider, build_provider
from .memory import SessionStore
from .models import AnalysisReport, ChatReply
from .rag import HybridRetriever, load_knowledge_base
from .sentinel_client import SentinelClient, SentinelError


class AnalyzeRequest(BaseModel):
    anomaly_id: int = Field(ge=1)


class ChatRequest(BaseModel):
    message: str = Field(min_length=1, max_length=4000)
    session_id: str | None = None
    anomaly_id: int | None = Field(default=None, ge=1)


def create_app(settings: Settings | None = None, provider: LLMProvider | None = None,
               sentinel: SentinelClient | None = None, kb: HybridRetriever | None = None) -> FastAPI:
    settings = settings or Settings.from_env()
    provider = provider or build_provider(settings)
    sentinel = sentinel or SentinelClient(settings.sentinel_url)
    kb = kb or load_knowledge_base()
    agent = Agent(provider, sentinel, kb, settings.max_steps)
    sessions = SessionStore()

    app = FastAPI(title="Sentinel Analyst", version="0.1.0")
    app.add_middleware(CORSMiddleware, allow_origins=["*"], allow_methods=["*"], allow_headers=["*"])

    @app.get("/health")
    def health() -> dict:
        try:
            sentinel.health()
            up = True
        except SentinelError:
            up = False
        return {"status": "ok", "provider": provider.name, "sentinel_reachable": up,
                "knowledge_chunks": len(kb.chunks), "sessions": len(sessions)}

    @app.post("/analyze", response_model=AnalysisReport)
    def analyze(req: AnalyzeRequest) -> AnalysisReport:
        try:
            return agent.analyze(req.anomaly_id)
        except LLMError as e:
            raise HTTPException(502, f"LLM provider error: {e}") from e
        except SentinelError as e:
            raise HTTPException(502, f"sentinel-server error: {e}") from e

    @app.post("/chat", response_model=ChatReply)
    def chat(req: ChatRequest) -> ChatReply:
        sid = req.session_id or uuid.uuid4().hex[:12]
        try:
            reply, messages, trace = agent.chat(sessions.get(sid), req.message, req.anomaly_id)
        except LLMError as e:
            raise HTTPException(502, f"LLM provider error: {e}") from e
        sessions.put(sid, messages)
        return ChatReply(session_id=sid, reply=reply, provider=provider.name, trace=trace)

    @app.delete("/sessions/{sid}")
    def delete_session(sid: str) -> dict:
        if not sessions.delete(sid):
            raise HTTPException(404, "session not found")
        return {"deleted": sid}

    @app.get("/knowledge/search")
    def search(q: str, k: int = 3) -> list[dict]:
        return [{"source": c.ref, "score": c.score, "text": c.text} for c in kb.search(q, max(1, min(k, 10)))]

    return app
