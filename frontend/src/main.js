import './styles.css';
import { createApi } from './api.js';
import { createStore } from './store.js';
import { connectLive, wsUrl } from './live.js';
import { h } from './ui/dom.js';
import { renderHeader } from './ui/header.js';
import { createCharts } from './ui/charts.js';
import { renderAnomalyList, renderDetail } from './ui/anomalies.js';
import { createChat } from './ui/chat.js';
import { renderTemplates } from './ui/templates.js';

const api = createApi();
const store = createStore();

const root = document.getElementById('app');
const headerEl = h('header', { class: 'topbar' });
const chartsEl = h('div', { class: 'charts' });
const tplEl = h('div', { class: 'templates' });
const listEl = h('div', { class: 'list' });
const detailEl = h('div', { class: 'detail' });
const chatEl = h('div', { class: 'chat' });
root.append(
  headerEl,
  h('main', { class: 'grid' },
    h('section', { class: 'col' }, chartsEl, h('div', { class: 'card' }, h('div', { class: 'card-title' }, 'Top log templates'), tplEl)),
    h('section', { class: 'col side' },
      h('div', { class: 'card' }, h('div', { class: 'card-title' }, 'Incidents'), listEl),
      h('div', { class: 'card' }, detailEl),
      h('div', { class: 'card' }, h('div', { class: 'card-title' }, 'Ask the analyst'), chatEl))),
);

const charts = createCharts(chartsEl);
createChat(chatEl, { api, getSelectedId: () => store.get().selectedId });

// ---- detail / analysis state ----
const detailState = { detail: null, forId: null, forEnd: null, reports: new Map(), analyzing: false, error: null };
const actions = {
  toggleSim: (running) => api.setSimulator({ running }).then((sim) => store.set({ sim })).catch(console.error),
  inject: (kind) => api.setSimulator({ incident: { kind, windows: 3 } }).then((sim) => store.set({ sim })).catch(console.error),
};

async function analyze() {
  const id = store.get().selectedId;
  if (id == null) return;
  detailState.analyzing = true;
  detailState.error = null;
  paintDetail();
  try {
    detailState.reports.set(id, await api.analyze(id));
  } catch (e) {
    detailState.error = e.message;
  }
  detailState.analyzing = false;
  paintDetail();
}

function paintDetail() {
  const id = store.get().selectedId;
  renderDetail(detailEl, detailState.forId === id ? detailState.detail : null, {
    report: detailState.reports.get(id), analyzing: detailState.analyzing, error: detailState.error, onAnalyze: analyze,
  });
}

async function loadDetail(id) {
  try {
    detailState.detail = await api.anomaly(id, 40);
    detailState.forId = id;
    detailState.forEnd = detailState.detail.end;
    detailState.error = null;
  } catch (e) {
    detailState.detail = null;
    detailState.error = e.message;
  }
  paintDetail();
}

// ---- render on state change (only the slices that changed) ----
let prev = {};
store.subscribe((s) => {
  if (s.windows !== prev.windows) charts.update(s.windows);
  if (s.anomalies !== prev.anomalies || s.selectedId !== prev.selectedId) {
    renderAnomalyList(listEl, s.anomalies, s.selectedId, (id) => store.select(id));
  }
  if (s.health !== prev.health || s.connected !== prev.connected || s.sim !== prev.sim || s.anomalies !== prev.anomalies || s.analyst !== prev.analyst) {
    renderHeader(headerEl, s, actions);
  }
  if (s.selectedId !== prev.selectedId) {
    detailState.error = null;
    if (s.selectedId != null) loadDetail(s.selectedId);
    else paintDetail();
  } else if (s.selectedId != null && s.anomalies !== prev.anomalies) {
    // an open incident grew → refresh its detail
    const a = s.anomalies.find((x) => x.id === s.selectedId);
    if (a && a.end !== detailState.forEnd) loadDetail(a.id);
  }
  prev = s;
});

// ---- data ----
async function refreshSlow() {
  try {
    store.set({ health: await api.health(), sim: await api.simulator() });
    renderTemplates(tplEl, await api.templates());
  } catch { /* server not up yet; retry on next tick */ }
  try { store.set({ analyst: await api.analystHealth() }); } catch { store.set({ analyst: null }); }
}

async function boot() {
  store.set({});
  try {
    store.setWindows(await api.windows(120));
    store.setAnomalies(await api.anomalies());
    const first = store.get().anomalies[0];
    if (first) store.select(first.id);
  } catch (e) {
    console.warn('initial load failed', e);
  }
  await refreshSlow();
  setInterval(refreshSlow, 3000);
  connectLive(wsUrl(), {
    onStatus: (connected) => store.set({ connected }),
    onMessage: (m) => {
      if (m.type === 'window') store.applyWindow(m.data);
      else if (m.type === 'anomaly') {
        const isNew = !store.get().anomalies.some((a) => a.id === m.data.id);
        store.upsertAnomaly(m.data);
        if (isNew && store.get().selectedId == null) store.select(m.data.id);
      }
    },
  });
}
boot();
