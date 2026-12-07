from __future__ import annotations

from typing import Literal

from pydantic import BaseModel, Field

Severity = Literal["low", "medium", "high", "critical"]


class TraceStep(BaseModel):
    kind: Literal["tool_call", "tool_result", "model", "error"]
    name: str = ""
    detail: str = ""


class AnalysisReport(BaseModel):
    anomaly_id: int | None = None
    summary: str
    root_cause: str
    severity: Severity = "medium"
    confidence: float = Field(0.5, ge=0.0, le=1.0)
    evidence: list[str] = Field(default_factory=list)
    remediation: list[str] = Field(default_factory=list)
    references: list[str] = Field(default_factory=list)
    provider: str = ""
    trace: list[TraceStep] = Field(default_factory=list)


class ChatReply(BaseModel):
    session_id: str
    reply: str
    provider: str = ""
    trace: list[TraceStep] = Field(default_factory=list)
