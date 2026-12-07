import { describe, expect, it, vi } from 'vitest';
import { MAX_WINDOWS, createStore } from '../store.js';

const w = (start) => ({ start, end: start + 5, features: {}, verdict: null });

describe('store', () => {
  it('keeps windows ordered, deduplicated and capped', () => {
    const s = createStore();
    s.applyWindow(w(10));
    s.applyWindow(w(0));
    s.applyWindow({ ...w(10), incident_id: 3 });
    expect(s.get().windows.map((x) => x.start)).toEqual([0, 10]);
    expect(s.get().windows[1].incident_id).toBe(3);
    for (let i = 0; i < MAX_WINDOWS + 20; i++) s.applyWindow(w(100 + i));
    expect(s.get().windows.length).toBe(MAX_WINDOWS);
    expect(s.get().windows.at(-1).start).toBe(100 + MAX_WINDOWS + 19);
  });
  it('upserts anomalies newest-first', () => {
    const s = createStore();
    s.upsertAnomaly({ id: 1, windows: 1 });
    s.upsertAnomaly({ id: 2, windows: 1 });
    s.upsertAnomaly({ id: 1, windows: 4 });
    expect(s.get().anomalies.map((a) => [a.id, a.windows])).toEqual([[2, 1], [1, 4]]);
    s.setAnomalies([{ id: 5 }, { id: 9 }]);
    expect(s.get().anomalies.map((a) => a.id)).toEqual([9, 5]);
  });
  it('notifies subscribers with immutable updates and supports unsubscribe', () => {
    const s = createStore();
    const fn = vi.fn();
    const off = s.subscribe(fn);
    const before = s.get();
    s.select(4);
    expect(fn).toHaveBeenCalledTimes(1);
    expect(s.get()).not.toBe(before);
    expect(before.selectedId).toBeNull();
    off();
    s.select(5);
    expect(fn).toHaveBeenCalledTimes(1);
  });
});
