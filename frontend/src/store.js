export const MAX_WINDOWS = 240;

/** Minimal observable store; state is replaced immutably so subscribers can diff cheaply. */
export function createStore() {
  let state = {
    windows: [],
    anomalies: [],
    selectedId: null,
    health: null,
    connected: false,
    sim: null,
  };
  const subs = new Set();
  const set = (patch) => {
    state = { ...state, ...patch };
    subs.forEach((f) => f(state));
  };
  return {
    get: () => state,
    subscribe(fn) {
      subs.add(fn);
      return () => subs.delete(fn);
    },
    set,
    setWindows(list) {
      const sorted = [...list].sort((a, b) => a.start - b.start);
      set({ windows: sorted.slice(-MAX_WINDOWS) });
    },
    /** Insert or replace a window (identified by its start time), keeping order and the size cap. */
    applyWindow(w) {
      const ws = state.windows.slice();
      const i = ws.findIndex((x) => x.start === w.start);
      if (i >= 0) ws[i] = w;
      else {
        ws.push(w);
        ws.sort((a, b) => a.start - b.start);
      }
      set({ windows: ws.slice(-MAX_WINDOWS) });
    },
    setAnomalies(list) {
      set({ anomalies: [...list].sort((a, b) => b.id - a.id) });
    },
    /** Insert or replace an anomaly (incidents grow as more windows join them). */
    upsertAnomaly(a) {
      const rest = state.anomalies.filter((x) => x.id !== a.id);
      set({ anomalies: [a, ...rest].sort((x, y) => y.id - x.id) });
    },
    select: (id) => set({ selectedId: id }),
  };
}
