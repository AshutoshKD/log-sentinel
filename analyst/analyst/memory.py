from __future__ import annotations

import threading
from collections import OrderedDict

from .llm.base import Message


class SessionStore:
    """Thread-safe LRU store of chat histories (system prompt excluded)."""

    def __init__(self, max_sessions: int = 200, max_messages: int = 40):
        self._d: OrderedDict[str, list[Message]] = OrderedDict()
        self._lock = threading.Lock()
        self.max_sessions, self.max_messages = max_sessions, max_messages

    def get(self, sid: str) -> list[Message]:
        with self._lock:
            hist = self._d.get(sid, [])
            if sid in self._d:
                self._d.move_to_end(sid)
            return list(hist)

    def put(self, sid: str, messages: list[Message]) -> None:
        trimmed = messages[-self.max_messages:]
        # never start a history in the middle of a tool exchange
        while trimmed and trimmed[0].role != "user":
            trimmed = trimmed[1:]
        with self._lock:
            self._d[sid] = trimmed
            self._d.move_to_end(sid)
            while len(self._d) > self.max_sessions:
                self._d.popitem(last=False)

    def delete(self, sid: str) -> bool:
        with self._lock:
            return self._d.pop(sid, None) is not None

    def __len__(self) -> int:
        return len(self._d)
