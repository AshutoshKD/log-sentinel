const pad = (n) => String(n).padStart(2, '0');

export function formatClock(ts) {
  if (!Number.isFinite(ts)) return '–';
  const d = new Date(ts * 1000);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function formatNumber(n, digits = 1) {
  if (!Number.isFinite(n)) return '–';
  const a = Math.abs(n);
  if (a >= 1e6) return (n / 1e6).toFixed(digits) + 'M';
  if (a >= 1e4) return (n / 1e3).toFixed(digits) + 'k';
  if (a >= 100) return n.toFixed(0);
  return n.toFixed(a >= 10 ? 1 : 2);
}

export const formatPct = (x) => (Number.isFinite(x) ? (x * 100).toFixed(1) + '%' : '–');
export const formatMs = (x) => (Number.isFinite(x) ? Math.round(x) + ' ms' : '–');

export const FEATURE_LABELS = {
  count: 'Log volume',
  error_rate: 'Error rate',
  warn_rate: 'Warn rate',
  distinct_templates: 'Distinct templates',
  new_templates: 'New templates',
  template_entropy: 'Template entropy',
  mean_latency: 'Mean latency',
  p95_latency: 'p95 latency',
};

export function formatFeature(name, value) {
  if (name.endsWith('_rate')) return formatPct(value);
  if (name.endsWith('latency')) return formatMs(value);
  return formatNumber(value);
}

export const featureLabel = (n) => FEATURE_LABELS[n] || n;

export const SEVERITY_ORDER = ['low', 'medium', 'high', 'critical'];

/** Pull a readable message out of an API error body ({error} from Rust, {detail} from FastAPI). */
export function errorMessage(body, fallback) {
  if (body && typeof body === 'object') {
    if (typeof body.error === 'string') return body.error;
    if (typeof body.detail === 'string') return body.detail;
    if (Array.isArray(body.detail) && body.detail[0]?.msg) return body.detail[0].msg;
  }
  return fallback;
}
