import { drawChart, nearestIndex } from '../chart.js';
import { formatClock, formatFeature, formatNumber, formatPct, formatMs } from '../format.js';
import { h } from './dom.js';

const SPECS = [
  { id: 'count', title: 'Log volume / window', series: [{ f: 'count' }], format: formatNumber },
  { id: 'err', title: 'Error & warn rate', series: [{ f: 'error_rate', color: '#f87171' }, { f: 'warn_rate', color: '#fbbf24' }], format: formatPct },
  { id: 'lat', title: 'Latency', series: [{ f: 'mean_latency', color: '#60a5fa' }, { f: 'p95_latency', color: '#a78bfa' }], format: formatMs },
  { id: 'score', title: 'Anomaly score (≥ 1 flags)', series: [{ score: true, color: '#34d399' }], format: (v) => v.toFixed(1), min: 0 },
];

/** Four canvas charts sharing a hover crosshair. */
export function createCharts(root) {
  const cards = SPECS.map((spec) => {
    const canvas = h('canvas', { class: 'chart' });
    const tip = h('div', { class: 'tip' });
    const card = h('div', { class: 'card chart-card' }, h('div', { class: 'card-title' }, spec.title), h('div', { class: 'chart-wrap' }, canvas, tip));
    root.append(card);
    return { spec, canvas, tip };
  });
  let windows = [];
  let hover = null;

  function draw() {
    const times = windows.map((w) => formatClock(w.start));
    const flags = windows.map((w) => !!w.verdict?.is_anomaly);
    cards.forEach((c) => {
      const series = c.spec.series.map((s) => ({
        color: s.color,
        values: windows.map((w) => (s.score ? w.verdict?.score ?? NaN : w.features[s.f])),
      }));
      c.layout = drawChart(c.canvas, series, {
        flags, times: [times[0], times[times.length - 1]].filter(Boolean), format: c.spec.format, hover, min: c.spec.min,
      });
      c.tip.textContent = '';
      if (hover != null && windows[hover]) {
        const w = windows[hover];
        const parts = c.spec.series.map((s) => (s.score ? `score ${(w.verdict?.score ?? 0).toFixed(2)}` : `${s.f}: ${formatFeature(s.f, w.features[s.f])}`));
        c.tip.textContent = `${formatClock(w.start)} · ${parts.join(' · ')}`;
      }
    });
  }

  cards.forEach((c) => {
    c.canvas.addEventListener('mousemove', (e) => {
      if (!c.layout) return;
      const r = c.canvas.getBoundingClientRect();
      hover = nearestIndex(e.clientX - r.left, c.layout.left, c.layout.width, c.layout.n);
      draw();
    });
    c.canvas.addEventListener('mouseleave', () => {
      hover = null;
      draw();
    });
  });
  if (typeof ResizeObserver !== 'undefined') new ResizeObserver(() => draw()).observe(root);

  return {
    update(ws) {
      windows = ws;
      draw();
    },
  };
}
