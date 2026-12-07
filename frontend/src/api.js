import { errorMessage } from './format.js';

export class ApiError extends Error {
  constructor(message, status) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

/** Small typed-ish wrapper around fetch. `fetchImpl` is injectable for tests. */
export function createApi(fetchImpl = (...a) => fetch(...a)) {
  async function request(method, url, body) {
    let res;
    try {
      res = await fetchImpl(url, {
        method,
        headers: body !== undefined ? { 'Content-Type': 'application/json' } : undefined,
        body: body !== undefined ? JSON.stringify(body) : undefined,
      });
    } catch (e) {
      throw new ApiError(`Network error: ${e.message || e}`, 0);
    }
    let data = null;
    try {
      data = await res.json();
    } catch {
      /* empty or non-JSON body */
    }
    if (!res.ok) throw new ApiError(errorMessage(data, `HTTP ${res.status}`), res.status);
    return data;
  }

  const qs = (o) => {
    const p = new URLSearchParams();
    Object.entries(o).forEach(([k, v]) => v != null && v !== '' && p.set(k, v));
    const s = p.toString();
    return s ? `?${s}` : '';
  };

  return {
    health: () => request('GET', '/api/health'),
    windows: (limit = 120) => request('GET', `/api/windows${qs({ limit })}`),
    anomalies: () => request('GET', '/api/anomalies'),
    anomaly: (id) => request('GET', `/api/anomalies/${encodeURIComponent(id)}`),
    templates: () => request('GET', '/api/templates'),
    logs: (params = {}) => request('GET', `/api/logs${qs(params)}`),
    simulator: () => request('GET', '/api/simulator'),
    setSimulator: (body) => request('POST', '/api/simulator', body),
    analyze: (anomalyId) => request('POST', '/analyst/analyze', { anomaly_id: anomalyId }),
    chat: (message, sessionId, anomalyId) =>
      request('POST', '/analyst/chat', { message, session_id: sessionId || null, anomaly_id: anomalyId ?? null }),
    analystHealth: () => request('GET', '/analyst/health'),
  };
}
