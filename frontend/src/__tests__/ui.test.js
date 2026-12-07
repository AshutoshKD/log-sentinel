import { describe, expect, it, vi } from 'vitest';
import { renderAnomalyList, renderDetail, renderReport } from '../ui/anomalies.js';
import { createChat } from '../ui/chat.js';
import { renderHeader } from '../ui/header.js';
import { renderTemplates } from '../ui/templates.js';
import { h } from '../ui/dom.js';

const detail = (over = {}) => ({
  id: 7, start: 1700000000, end: 1700000015, windows: 3, peak_score: 3.14, severity: 'high',
  components: { iforest: 1.2, autoencoder: 0.4, ewma: 3.3 },
  contributions: [{ feature: 'error_rate', value: 0.31, baseline: 0.02, z: 18 }],
  new_templates: [{ id: 1, template: 'NPE at <*>' }],
  top_templates: [{ id: 2, template: 'pool exhausted', count: 120, baseline_per_window: 0 }],
  logs: [{ ts: 1700000001, level: 'error', service: 'db', message: 'boom' }], ...over,
});

describe('dom helper', () => {
  it('never interprets strings as HTML', () => {
    const el = h('div', {}, '<img src=x onerror=alert(1)>');
    expect(el.querySelector('img')).toBeNull();
    expect(el.textContent).toBe('<img src=x onerror=alert(1)>');
  });
  it('handles props, handlers and nested children', () => {
    const fn = vi.fn();
    const el = h('button', { class: 'a', hidden: false, onclick: fn }, [['x', null], 'y', false]);
    el.click();
    expect(fn).toHaveBeenCalled();
    expect(el.className).toBe('a');
    expect(h('button', { disabled: true }).disabled).toBe(true);
    expect(el.hasAttribute('hidden')).toBe(false);
    expect(el.textContent).toBe('xy');
  });
});

describe('anomaly list', () => {
  it('shows an empty state, then rows with selection', () => {
    const root = h('div');
    renderAnomalyList(root, [], null, () => {});
    expect(root.textContent).toContain('No incidents yet');
    const onSelect = vi.fn();
    const a = { id: 3, start: 1700000000, severity: 'critical', windows: 2, peak_score: 5.5, contributions: [{ feature: 'count', z: -12 }] };
    renderAnomalyList(root, [a], 3, onSelect);
    const row = root.querySelector('.row');
    expect(row.classList.contains('selected')).toBe(true);
    expect(row.textContent).toContain('#3');
    expect(row.textContent).toContain('Log volume z=-12.0');
    row.click();
    expect(onSelect).toHaveBeenCalledWith(3);
  });
});

describe('detail + report', () => {
  it('renders sections and escapes hostile log content', () => {
    const root = h('div');
    const d = detail({ logs: [{ ts: 1, level: 'error', service: '<b>x</b>', message: '<script>alert(1)</script>' }] });
    renderDetail(root, d, { onAnalyze() {} });
    expect(root.querySelector('script')).toBeNull();
    expect(root.querySelector('.logs b')).toBeNull();
    expect(root.textContent).toContain('<script>alert(1)</script>');
    expect(root.textContent).toContain('Deviating metrics');
    expect(root.textContent).toContain('NPE at <*>');
    expect(root.textContent).toContain('Analyze with AI');
  });
  it('shows the empty state and analysis button states', () => {
    const root = h('div');
    renderDetail(root, null, {});
    expect(root.textContent).toContain('Select an incident');
    const onAnalyze = vi.fn();
    renderDetail(root, detail(), { analyzing: true, onAnalyze });
    expect(root.querySelector('.btn.primary').disabled).toBe(true);
    expect(root.querySelector('.btn.primary').textContent).toBe('Analyzing…');
    renderDetail(root, detail(), { error: 'LLM provider error: quota', onAnalyze });
    expect(root.querySelector('.error').textContent).toContain('quota');
    renderDetail(root, detail(), { onAnalyze });
    root.querySelector('.btn.primary').click();
    expect(onAnalyze).toHaveBeenCalled();
  });
  it('renders an analysis report with trace', () => {
    const el = renderReport({
      summary: 'Pool exhausted.', root_cause: 'DB pool', confidence: 0.82, evidence: ['e1'], remediation: ['r1', 'r2'],
      references: ['runbook_db'], provider: 'mock', trace: [{ kind: 'tool_call', name: 'get_anomaly', detail: '{}' }],
    });
    expect(el.querySelector('.fill').style.width).toBe('82%');
    expect(el.querySelectorAll('ol li').length).toBe(2);
    expect(el.textContent).toContain('runbook_db');
    expect(el.querySelector('summary').textContent).toContain('1 steps');
  });
});

describe('header & templates', () => {
  const base = { connected: true, anomalies: [], health: { trained: false, warmup: [12, 40], windows_seen: 12, templates: 5 }, sim: { running: true }, analyst: { provider: 'mock' } };
  it('shows training progress and wires simulator actions', () => {
    const root = h('div');
    const actions = { toggleSim: vi.fn(), inject: vi.fn() };
    renderHeader(root, base, actions);
    expect(root.textContent).toContain('Training 12/40');
    expect(root.textContent).toContain('LLM: mock');
    expect(root.textContent).toContain('LIVE');
    const buttons = [...root.querySelectorAll('button')];
    buttons[0].click();
    expect(actions.toggleSim).toHaveBeenCalledWith(false);
    buttons.find((b) => b.textContent === 'Bad deploy').click();
    expect(actions.inject).toHaveBeenCalledWith('bad_deploy');
  });
  it('handles offline / ready states', () => {
    const root = h('div');
    renderHeader(root, { ...base, connected: false, health: { ...base.health, trained: true }, sim: null, analyst: null }, {});
    expect(root.textContent).toContain('OFFLINE');
    expect(root.textContent).toContain('Model ready');
    expect(root.textContent).toContain('Resume');
  });
  it('renders template bars', () => {
    const root = h('div');
    renderTemplates(root, [{ id: 1, template: 'a <*>', count: 10 }, { id: 2, template: 'b', count: 5 }]);
    const bars = root.querySelectorAll('.tpl-bar');
    expect(bars[0].style.width).toBe('100%');
    expect(bars[1].style.width).toBe('50%');
    renderTemplates(root, []);
    expect(root.textContent).toContain('No templates');
  });
});

describe('chat', () => {
  const flush = () => new Promise((r) => setTimeout(r, 0));
  const setup = (chat) => {
    const root = h('div');
    document.body.append(root);
    createChat(root, { api: { chat }, getSelectedId: () => 7 });
    return root;
  };
  it('sends messages with session continuity and context', async () => {
    const chat = vi.fn(async () => ({ session_id: 'abc', reply: 'It was the DB pool', trace: [{ kind: 'tool_call', name: 'get_anomaly', detail: '{}' }] }));
    const root = setup(chat);
    const input = root.querySelector('input[type=text]');
    input.value = 'why?';
    root.querySelector('form').dispatchEvent(new Event('submit', { cancelable: true }));
    await flush();
    expect(chat).toHaveBeenCalledWith('why?', null, 7);
    expect(root.textContent).toContain('It was the DB pool');
    expect(root.textContent).toContain('1 tool call(s)');
    input.value = 'and then?';
    root.querySelector('form').dispatchEvent(new Event('submit', { cancelable: true }));
    await flush();
    expect(chat).toHaveBeenLastCalledWith('and then?', 'abc', 7);
  });
  it('shows errors and ignores blank input', async () => {
    const chat = vi.fn(async () => { throw new Error('LLM provider error: quota'); });
    const root = setup(chat);
    const form = root.querySelector('form');
    form.dispatchEvent(new Event('submit', { cancelable: true }));
    await flush();
    expect(chat).not.toHaveBeenCalled();
    root.querySelector('input[type=text]').value = 'hi';
    form.dispatchEvent(new Event('submit', { cancelable: true }));
    await flush();
    expect(root.querySelector('.bubble.error').textContent).toContain('quota');
    expect(root.querySelector('.pending')).toBeNull();
    expect(root.querySelector('button[type=submit]').disabled).toBe(false);
  });
});
