import { describe, expect, it } from 'vitest';
import { flagRuns, linearScale, nearestIndex, niceTicks } from '../chart.js';

describe('chart helpers', () => {
  it('scales linearly and survives a zero span', () => {
    const s = linearScale(0, 10, 100, 0);
    expect(s(0)).toBe(100);
    expect(s(10)).toBe(0);
    expect(s(5)).toBe(50);
    expect(Number.isFinite(linearScale(3, 3, 0, 10)(3))).toBe(true);
  });
  it('produces nice ticks that cover the range', () => {
    const t = niceTicks(0, 97, 4);
    expect(t[0]).toBeLessThanOrEqual(0);
    expect(t[t.length - 1]).toBeGreaterThanOrEqual(97);
    expect(t).toEqual([0, 50, 100]);
    expect(niceTicks(0, 10, 5)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(niceTicks(5, 5).length).toBeGreaterThanOrEqual(2);
    expect(niceTicks(NaN, 1)).toEqual([0, 1]);
  });
  it('maps pixels to the nearest point', () => {
    expect(nearestIndex(0, 40, 200, 11)).toBe(0);
    expect(nearestIndex(140, 40, 200, 11)).toBe(5);
    expect(nearestIndex(9999, 40, 200, 11)).toBe(10);
    expect(nearestIndex(50, 40, 200, 1)).toBe(0);
  });
  it('finds runs of flagged points', () => {
    expect(flagRuns([false, true, true, false, true])).toEqual([{ from: 1, to: 2 }, { from: 4, to: 4 }]);
    expect(flagRuns([])).toEqual([]);
    expect(flagRuns([true, true])).toEqual([{ from: 0, to: 1 }]);
  });
});
