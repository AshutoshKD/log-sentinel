import { describe, expect, it, vi } from 'vitest';
import { connectLive, wsUrl } from '../live.js';

class FakeWS {
  static all = [];
  constructor(url) { this.url = url; FakeWS.all.push(this); }
  close() { this.onclose?.(); }
}

describe('connectLive', () => {
  it('delivers parsed messages and ignores garbage', () => {
    FakeWS.all = [];
    const onMessage = vi.fn();
    connectLive('ws://x/ws', { onMessage, WebSocketImpl: FakeWS, setTimer: vi.fn() });
    const ws = FakeWS.all[0];
    ws.onmessage({ data: '{"type":"window","data":{"a":1}}' });
    ws.onmessage({ data: 'not json' });
    expect(onMessage).toHaveBeenCalledTimes(1);
    expect(onMessage).toHaveBeenCalledWith({ type: 'window', data: { a: 1 } });
  });
  it('reconnects with exponential backoff and resets after success', () => {
    FakeWS.all = [];
    const delays = [];
    const timers = [];
    const status = [];
    connectLive('ws://x/ws', { onMessage() {}, onStatus: (s) => status.push(s), WebSocketImpl: FakeWS, maxDelay: 2000,
      setTimer: (fn, d) => { delays.push(d); timers.push(fn); } });
    FakeWS.all[0].onclose();
    timers.shift()();
    FakeWS.all[1].onclose();
    timers.shift()();
    FakeWS.all[2].onclose();
    expect(delays).toEqual([500, 1000, 2000]);
    timers.shift()();
    FakeWS.all[3].onopen();
    FakeWS.all[3].onclose();
    expect(delays.at(-1)).toBe(500);
    expect(status).toEqual([false, false, false, true, false]);
  });
  it('does not reconnect after close()', () => {
    FakeWS.all = [];
    const setTimer = vi.fn();
    const c = connectLive('ws://x/ws', { onMessage() {}, WebSocketImpl: FakeWS, setTimer });
    c.close();
    expect(setTimer).not.toHaveBeenCalled();
  });
  it('derives ws url from location', () => {
    expect(wsUrl({ protocol: 'https:', host: 'a.b' })).toBe('wss://a.b/ws');
    expect(wsUrl({ protocol: 'http:', host: 'localhost:5173' })).toBe('ws://localhost:5173/ws');
  });
});
