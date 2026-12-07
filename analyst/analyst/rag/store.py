"""Hybrid retrieval: BM25 (lexical) + character-trigram TF-IDF cosine (fuzzy), fused with RRF."""
from __future__ import annotations

import math
import re
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

from .text import tokenize, trigrams

KB_DIR = Path(__file__).resolve().parent.parent / "knowledge"


@dataclass(frozen=True)
class Chunk:
    doc: str
    heading: str
    text: str
    score: float = 0.0

    @property
    def ref(self) -> str:
        return f"{self.doc} › {self.heading}" if self.heading else self.doc


def chunk_markdown(doc: str, md: str) -> list[Chunk]:
    """Split on level-2/3 headings; the document title (# …) is prefixed to each chunk for context."""
    title = ""
    chunks: list[Chunk] = []
    heading, buf = "", []

    def flush() -> None:
        body = "\n".join(buf).strip()
        if body:
            chunks.append(Chunk(doc, heading or title, f"{title}\n{heading}\n{body}".strip()))

    for line in md.splitlines():
        if line.startswith("# ") and not title:
            title = line[2:].strip()
        elif re.match(r"^#{2,3} ", line):
            flush()
            heading, buf = line.lstrip("# ").strip(), []
        else:
            buf.append(line)
    flush()
    return chunks


def load_knowledge_base(directory: Path | None = None) -> "HybridRetriever":
    d = directory or KB_DIR
    chunks: list[Chunk] = []
    for p in sorted(d.glob("*.md")):
        chunks += chunk_markdown(p.stem, p.read_text(encoding="utf-8"))
    return HybridRetriever(chunks)


class HybridRetriever:
    def __init__(self, chunks: list[Chunk], k1: float = 1.5, b: float = 0.75, rrf_k: int = 60):
        self.chunks = chunks
        self.k1, self.b, self.rrf_k = k1, b, rrf_k
        self._tok = [tokenize(c.text) for c in chunks]
        self._tf = [Counter(t) for t in self._tok]
        n = max(len(chunks), 1)
        self._avgdl = (sum(len(t) for t in self._tok) / n) or 1.0
        df = Counter(w for t in self._tok for w in set(t))
        self._idf = {w: math.log(1 + (n - d + 0.5) / (d + 0.5)) for w, d in df.items()}
        # trigram TF-IDF vectors
        tg = [Counter(trigrams(c.text)) for c in chunks]
        tdf = Counter(g for c in tg for g in c)
        self._tidf = {g: math.log(1 + n / d) for g, d in tdf.items()}
        self._tvec = [self._normalise({g: f * self._tidf[g] for g, f in c.items()}) for c in tg]

    @staticmethod
    def _normalise(v: dict[str, float]) -> dict[str, float]:
        norm = math.sqrt(sum(x * x for x in v.values())) or 1.0
        return {k: x / norm for k, x in v.items()}

    def _bm25(self, q: list[str]) -> list[float]:
        scores = []
        for tf, toks in zip(self._tf, self._tok):
            dl, s = len(toks), 0.0
            for w in q:
                f = tf.get(w, 0)
                if f:
                    s += self._idf.get(w, 0.0) * f * (self.k1 + 1) / (f + self.k1 * (1 - self.b + self.b * dl / self._avgdl))
            scores.append(s)
        return scores

    def _fuzzy(self, query: str) -> list[float]:
        qv = self._normalise({g: f * self._tidf.get(g, 0.0) for g, f in Counter(trigrams(query)).items()})
        return [sum(w * dv.get(g, 0.0) for g, w in qv.items()) for dv in self._tvec]

    def search(self, query: str, k: int = 4) -> list[Chunk]:
        if not self.chunks or not query.strip():
            return []
        lex, fuz = self._bm25(tokenize(query)), self._fuzzy(query)
        fused: dict[int, float] = {}
        for scores in (lex, fuz):
            ranked = sorted(range(len(scores)), key=lambda i: scores[i], reverse=True)
            for rank, i in enumerate(ranked):
                if scores[i] > 0:
                    fused[i] = fused.get(i, 0.0) + 1.0 / (self.rrf_k + rank + 1)
        top = sorted(fused, key=fused.get, reverse=True)[:k]  # type: ignore[arg-type]
        return [Chunk(self.chunks[i].doc, self.chunks[i].heading, self.chunks[i].text, round(fused[i], 5)) for i in top]
