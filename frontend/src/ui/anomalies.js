import { clear, h, badge } from './dom.js';
import { featureLabel, formatClock, formatFeature, formatNumber } from '../format.js';

export function renderAnomalyList(root, anomalies, selectedId, onSelect) {
  clear(root);
  if (!anomalies.length) {
    root.append(h('div', { class: 'empty' }, 'No incidents yet. Use ', h('b', {}, 'Inject'), ' above to simulate one.'));
    return;
  }
  anomalies.forEach((a) =>
    root.append(
      h('button', { class: `row ${a.id === selectedId ? 'selected' : ''}`, onclick: () => onSelect(a.id) },
        badge(a.severity, `sev-${a.severity}`),
        h('span', { class: 'row-main' },
          h('b', {}, `#${a.id}`), ' ', formatClock(a.start),
          h('span', { class: 'sub' }, a.contributions[0] ? ` ${featureLabel(a.contributions[0].feature)} z=${a.contributions[0].z.toFixed(1)}` : '')),
        h('span', { class: 'sub' }, `${a.windows}w · ${a.peak_score.toFixed(1)}`),
      )),
  );
}

function table(head, rows) {
  return h('table', {}, h('thead', {}, h('tr', {}, head.map((x) => h('th', {}, x)))), h('tbody', {}, rows.map((r) => h('tr', {}, r.map((c) => h('td', {}, c))))));
}

export function renderDetail(root, detail, { report, analyzing, error, onAnalyze }) {
  clear(root);
  if (!detail) {
    root.append(h('div', { class: 'empty' }, 'Select an incident to inspect it.'));
    return;
  }
  root.append(
    h('div', { class: 'detail-head' },
      h('h3', {}, `Incident #${detail.id} `, badge(detail.severity, `sev-${detail.severity}`)),
      h('span', { class: 'sub' }, `${formatClock(detail.start)} → ${formatClock(detail.end)} · ${detail.windows} window(s) · peak score ${detail.peak_score.toFixed(2)}`),
    ),
    h('div', { class: 'components' },
      ...Object.entries(detail.components).map(([k, v]) => h('span', { class: `pill ${v >= 1 ? 'bad' : 'muted'}`, title: 'ratio to model threshold' }, `${k} ${v.toFixed(2)}`))),
  );
  if (detail.contributions.length) {
    root.append(h('h4', {}, 'Deviating metrics'),
      table(['Metric', 'Value', 'Baseline', 'z'], detail.contributions.map((c) => [featureLabel(c.feature), formatFeature(c.feature, c.value), formatFeature(c.feature, c.baseline), c.z.toFixed(1)])));
  }
  if (detail.new_templates.length) {
    root.append(h('h4', {}, 'New log templates'), h('ul', { class: 'mono' }, detail.new_templates.map((t) => h('li', {}, t.template))));
  }
  if (detail.top_templates.length) {
    root.append(h('h4', {}, 'Most elevated templates'),
      table(['Template', 'Count', 'Baseline/win'], detail.top_templates.slice(0, 5).map((t) => [h('span', { class: 'mono' }, t.template), formatNumber(t.count), formatNumber(t.baseline_per_window)])));
  }
  if (detail.logs.length) {
    root.append(h('h4', {}, 'Sample logs'),
      h('div', { class: 'logs mono' }, detail.logs.slice(0, 12).map((l) =>
        h('div', { class: `log lvl-${l.level}` }, `${formatClock(l.ts)} ${l.level.toUpperCase().padEnd(5)} ${l.service || '-'}: ${l.message}`))));
  }
  root.append(h('div', { class: 'analysis' },
    h('div', { class: 'analysis-head' }, h('h4', {}, 'AI analysis'),
      h('button', { class: 'btn primary', disabled: analyzing, onclick: onAnalyze }, analyzing ? 'Analyzing…' : report ? 'Re-run analysis' : '✦ Analyze with AI')),
    error && h('div', { class: 'error' }, error),
    report && renderReport(report)));
}

export function renderReport(r) {
  const list = (items) => h('ul', {}, items.map((i) => h('li', {}, i)));
  return h('div', { class: 'report' },
    h('p', { class: 'summary' }, r.summary),
    h('div', { class: 'kv' }, h('span', { class: 'k' }, 'Root cause'), h('span', {}, r.root_cause)),
    h('div', { class: 'kv' }, h('span', { class: 'k' }, 'Confidence'),
      h('span', { class: 'bar' }, h('span', { class: 'fill', style: { width: `${Math.round(r.confidence * 100)}%` } })), h('span', {}, `${Math.round(r.confidence * 100)}%`)),
    r.evidence.length ? h('div', {}, h('div', { class: 'k' }, 'Evidence'), list(r.evidence)) : null,
    r.remediation.length ? h('div', {}, h('div', { class: 'k' }, 'Recommended actions'), h('ol', {}, r.remediation.map((i) => h('li', {}, i)))) : null,
    r.references.length ? h('div', { class: 'sub' }, 'Sources: ', r.references.join(', ')) : null,
    r.trace.length
      ? h('details', {}, h('summary', {}, `Agent trace (${r.trace.length} steps · provider ${r.provider})`),
          h('div', { class: 'mono trace' }, r.trace.map((t) => h('div', { class: `t-${t.kind}` }, `${t.kind}${t.name ? ' ' + t.name : ''}: ${t.detail}`))))
      : null,
  );
}
