import { describe, expect, it } from 'vitest';
import { errorMessage, featureLabel, formatFeature, formatMs, formatNumber, formatPct } from '../format.js';

describe('format', () => {
  it('formats numbers compactly', () => {
    expect(formatNumber(5.678)).toBe('5.68');
    expect(formatNumber(42.04)).toBe('42.0');
    expect(formatNumber(420)).toBe('420');
    expect(formatNumber(12500)).toBe('12.5k');
    expect(formatNumber(3_200_000)).toBe('3.2M');
    expect(formatNumber(NaN)).toBe('–');
  });
  it('formats rates and latency', () => {
    expect(formatPct(0.0312)).toBe('3.1%');
    expect(formatMs(41.6)).toBe('42 ms');
    expect(formatFeature('error_rate', 0.5)).toBe('50.0%');
    expect(formatFeature('p95_latency', 90)).toBe('90 ms');
    expect(formatFeature('count', 100)).toBe('100');
    expect(formatPct(undefined)).toBe('–');
  });
  it('labels features', () => {
    expect(featureLabel('error_rate')).toBe('Error rate');
    expect(featureLabel('mystery')).toBe('mystery');
  });
  it('extracts error messages from both backends', () => {
    expect(errorMessage({ error: 'rust says no' }, 'x')).toBe('rust says no');
    expect(errorMessage({ detail: 'python says no' }, 'x')).toBe('python says no');
    expect(errorMessage({ detail: [{ msg: 'field required' }] }, 'x')).toBe('field required');
    expect(errorMessage(null, 'fallback')).toBe('fallback');
  });
});
