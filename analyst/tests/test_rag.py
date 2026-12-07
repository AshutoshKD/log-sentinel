from analyst.rag import HybridRetriever
from analyst.rag.store import Chunk, chunk_markdown
from analyst.rag.text import stem, tokenize, trigrams


def test_tokenize_drops_stopwords_and_stems():
    assert tokenize("The connections are exhausted") == ["connection", "exhaust"]
    assert stem("is") == "is" and stem("ed") == "ed"
    assert tokenize("") == []


def test_trigrams():
    assert trigrams("ab") == [" ab", "ab "]


def test_chunking_keeps_title_and_headings():
    md = "# Title\n\nintro ignored? no, no heading\n\n## A\nalpha text\n\n### B\nbeta text\n"
    chunks = chunk_markdown("doc", md)
    assert [c.heading for c in chunks] == ["Title", "A", "B"]
    assert all("Title" in c.text for c in chunks)
    assert chunks[1].ref == "doc › A"


def test_kb_loads_all_documents(kb):
    docs = {c.doc for c in kb.chunks}
    assert {"runbook_db_connection_pool", "runbook_latency_degradation", "runbook_bad_deploy",
            "runbook_traffic_drop", "past_incidents", "triage_general"} <= docs


def test_search_finds_the_right_runbook(kb):
    cases = {
        "Connection pool exhausted for db-primary": "runbook_db_connection_pool",
        "Slow response from payment-gateway took ms": "runbook_latency_degradation",
        "NullPointerException after deploy new template": "runbook_bad_deploy",
        "No healthy upstream available traffic collapse": "runbook_traffic_drop",
    }
    for q, doc in cases.items():
        hits = kb.search(q, 3)
        assert hits and hits[0].doc in (doc, "past_incidents"), (q, [h.ref for h in hits])
        assert doc in {h.doc for h in hits}, (q, [h.ref for h in hits])


def test_fuzzy_match_survives_typos(kb):
    hits = kb.search("connecton pol exhaustd", 3)
    assert any(h.doc == "runbook_db_connection_pool" for h in hits)


def test_edge_cases(kb):
    assert kb.search("", 3) == []
    assert kb.search("   ", 3) == []
    assert len(kb.search("incident", 2)) <= 2
    assert HybridRetriever([]).search("anything") == []
    assert kb.search("zzzzqqqq xxxyyy", 3) == [] or all(isinstance(h, Chunk) for h in kb.search("zzzzqqqq xxxyyy", 3))


def test_scores_are_descending(kb):
    scores = [h.score for h in kb.search("error rate database connection", 5)]
    assert scores == sorted(scores, reverse=True)
