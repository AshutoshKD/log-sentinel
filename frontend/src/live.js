/**
 * WebSocket client with exponential-backoff reconnect.
 * Dependencies are injectable so the reconnect logic is unit-testable.
 */
export function connectLive(url, { onMessage, onStatus = () => {}, WebSocketImpl = WebSocket, setTimer = setTimeout, maxDelay = 10000 }) {
  let ws = null;
  let attempt = 0;
  let closed = false;

  const open = () => {
    ws = new WebSocketImpl(url);
    ws.onopen = () => {
      attempt = 0;
      onStatus(true);
    };
    ws.onmessage = (ev) => {
      try {
        onMessage(JSON.parse(ev.data));
      } catch {
        /* ignore malformed frames */
      }
    };
    ws.onclose = () => {
      onStatus(false);
      if (closed) return;
      const delay = Math.min(500 * 2 ** attempt, maxDelay);
      attempt += 1;
      setTimer(open, delay);
    };
    ws.onerror = () => ws.close();
  };
  open();
  return {
    close() {
      closed = true;
      ws?.close();
    },
  };
}

export function wsUrl(loc = window.location) {
  return `${loc.protocol === 'https:' ? 'wss' : 'ws'}://${loc.host}/ws`;
}
