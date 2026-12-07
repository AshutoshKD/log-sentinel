import { h, clear } from './dom.js';

const INCIDENTS = [
  ['error_spike', 'DB pool exhaustion'],
  ['latency_spike', 'Slow dependency'],
  ['bad_deploy', 'Bad deploy'],
  ['traffic_drop', 'Traffic drop'],
];

export function renderHeader(root, state, actions) {
  const hl = state.health;
  const warm = hl && !hl.trained ? `Training ${hl.warmup[0]}/${hl.warmup[1]}` : hl ? 'Model ready' : 'Connecting…';
  const sim = state.sim;
  clear(root).append(
    h('div', { class: 'brand' },
      h('span', { class: 'logo' }), h('h1', {}, 'Log Sentinel'),
      h('span', { class: `pill ${state.connected ? 'ok' : 'bad'}` }, state.connected ? 'LIVE' : 'OFFLINE'),
      h('span', { class: `pill ${hl?.trained ? 'ok' : 'warn'}` }, warm),
      state.analyst && h('span', { class: 'pill muted', title: 'LLM provider' }, `LLM: ${state.analyst.provider}`),
    ),
    h('div', { class: 'stats' },
      h('span', {}, h('b', {}, hl?.windows_seen ?? 0), ' windows'),
      h('span', {}, h('b', {}, state.anomalies.length), ' incidents'),
      h('span', {}, h('b', {}, hl?.templates ?? 0), ' templates'),
    ),
    h('div', { class: 'sim' },
      h('span', { class: 'label' }, 'Simulator'),
      h('button', { class: 'btn', onclick: () => actions.toggleSim(!(sim?.running)) }, sim?.running ? '⏸ Pause' : '▶ Resume'),
      h('span', { class: 'label' }, 'Inject:'),
      ...INCIDENTS.map(([kind, label]) =>
        h('button', { class: 'btn danger', title: `Inject ${label}`, onclick: () => actions.inject(kind) }, label)),
      sim?.active_incident && h('span', { class: 'pill bad' }, `⚠ ${sim.active_incident} (${sim.incident_windows_left})`),
    ),
  );
}
