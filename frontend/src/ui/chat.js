import { h, clear } from './dom.js';

/** Chat panel; owns its own message list and session id. */
export function createChat(root, { api, getSelectedId }) {
  let sessionId = null;
  const log = h('div', { class: 'chat-log' });
  const input = h('input', { type: 'text', placeholder: 'Ask about incidents, e.g. "why did errors spike?"', maxlength: '4000' });
  const ctx = h('input', { type: 'checkbox', id: 'ctx', checked: true });
  const send = h('button', { class: 'btn primary', type: 'submit' }, 'Send');
  const form = h('form', { class: 'chat-form' }, input, send);
  root.append(log, form, h('label', { class: 'sub', for: 'ctx' }, ctx, ' include selected incident as context'));

  function bubble(role, text, trace) {
    const b = h('div', { class: `bubble ${role}` }, h('div', {}, text));
    if (trace?.length) {
      b.append(h('details', {}, h('summary', {}, `${trace.filter((t) => t.kind === 'tool_call').length} tool call(s)`),
        h('div', { class: 'mono trace' }, trace.map((t) => h('div', {}, `${t.kind} ${t.name}: ${t.detail}`)))));
    }
    log.append(b);
    log.scrollTop = log.scrollHeight;
    return b;
  }

  bubble('bot', 'Hi! Ask me about detected incidents, their likely causes, or how to remediate them.');

  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const text = input.value.trim();
    if (!text) return;
    input.value = '';
    bubble('user', text);
    const pending = bubble('bot pending', 'Thinking…');
    send.disabled = true;
    try {
      const res = await api.chat(text, sessionId, ctx.checked ? getSelectedId() : null);
      sessionId = res.session_id;
      pending.remove();
      bubble('bot', res.reply, res.trace);
    } catch (err) {
      pending.remove();
      bubble('bot error', `Error: ${err.message}`);
    } finally {
      send.disabled = false;
      input.focus();
    }
  });

  return { reset: () => { sessionId = null; clear(log); } };
}
