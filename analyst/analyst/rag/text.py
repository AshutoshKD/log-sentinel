from __future__ import annotations

import re

STOPWORDS = frozenset(
    "a an and are as at be by for from has have in is it its of on or that the this to was were will with "
    "we you your our not no but if then than so do does did can could should would into over after before".split()
)
_TOKEN = re.compile(r"[a-z0-9_]+")


def stem(w: str) -> str:
    """Very light suffix stripping (good enough for BM25 over ops docs)."""
    for suf in ("ing", "ed", "es", "s"):
        if w.endswith(suf) and len(w) - len(suf) >= 3:
            return w[: -len(suf)]
    return w


def tokenize(text: str) -> list[str]:
    return [stem(t) for t in _TOKEN.findall(text.lower()) if t not in STOPWORDS and len(t) > 1]


def trigrams(text: str) -> list[str]:
    s = " " + " ".join(_TOKEN.findall(text.lower())) + " "
    return [s[i : i + 3] for i in range(len(s) - 2)]
