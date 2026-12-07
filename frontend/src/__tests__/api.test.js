import { describe, expect, it, vi } from 'vitest';
import { ApiError, createApi } from '../api.js';

const ok = (body, status = 200) => ({ ok: status < 400, status, json: async () => body });

describe('api', () => {
  it('builds URLs and query strings', async () => {
    const f = vi.fn(async () => ok([]));
    const api = createApi(f);
    await api.windows(50);
    await api.logs({ level: 'error', q: '', limit: 5, start: null });
    await api.anomaly('7/../x');
    expect(f.mock.calls[0][0]).toBe('/api/windows?limit=50');
    expect(f.mock.calls[1][0]).toBe('/api/logs?level=error&limit=5');
    expect(f.mock.calls[2][0]).toBe('/api/anomalies/7%2F..%2Fx');
  });
  it('sends JSON bodies', async () => {
    const f = vi.fn(async () => ok({ session_id: 's', reply: 'hi', trace: [] }));
    await createApi(f).chat('hello', null, 3);
    const [url, init] = f.mock.calls[0];
    expect(url).toBe('/analyst/chat');
    expect(init.method).toBe('POST');
    expect(JSON.parse(init.body)).toEqual({ message: 'hello', session_id: null, anomaly_id: 3 });
    expect(init.headers['Content-Type']).toBe('application/json');
  });
  it('turns HTTP errors into ApiError with the server message', async () => {
    const api = createApi(async () => ok({ error: 'anomaly 9 not found' }, 404));
    await expect(api.anomaly(9)).rejects.toMatchObject({ name: 'ApiError', status: 404, message: 'anomaly 9 not found' });
    const api2 = createApi(async () => ({ ok: false, status: 502, json: async () => { throw new Error('html'); } }));
    await expect(api2.health()).rejects.toThrow('HTTP 502');
  });
  it('wraps network failures', async () => {
    const api = createApi(async () => { throw new TypeError('Failed to fetch'); });
    const err = await api.health().catch((e) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err.status).toBe(0);
    expect(err.message).toContain('Failed to fetch');
  });
});
