"""Thin HTTP client for the Rust sentinel-server API."""
from __future__ import annotations

from typing import Any

import httpx


class SentinelError(RuntimeError):
    pass


class SentinelClient:
    def __init__(self, base_url: str = "http://localhost:8080", client: httpx.Client | None = None, timeout: float = 10.0):
        self._c = client or httpx.Client(base_url=base_url.rstrip("/"), timeout=timeout)

    def _get(self, path: str, params: dict[str, Any] | None = None) -> Any:
        try:
            r = self._c.get(path, params={k: v for k, v in (params or {}).items() if v is not None})
        except httpx.HTTPError as e:
            raise SentinelError(f"sentinel-server unreachable: {e}") from e
        if r.status_code == 404:
            raise SentinelError(f"not found: {path}")
        if r.status_code != 200:
            raise SentinelError(f"sentinel-server error {r.status_code}: {r.text[:200]}")
        return r.json()

    def health(self) -> dict[str, Any]:
        return self._get("/api/health")

    def anomaly(self, anomaly_id: int, limit: int = 40) -> dict[str, Any]:
        return self._get(f"/api/anomalies/{int(anomaly_id)}", {"limit": limit})

    def anomalies(self) -> list[dict[str, Any]]:
        return self._get("/api/anomalies")

    def logs(self, start: float | None = None, end: float | None = None, level: str | None = None,
             q: str | None = None, limit: int = 50) -> list[dict[str, Any]]:
        return self._get("/api/logs", {"start": start, "end": end, "level": level, "q": q, "limit": limit})

    def windows(self, limit: int = 30) -> list[dict[str, Any]]:
        return self._get("/api/windows", {"limit": limit})
