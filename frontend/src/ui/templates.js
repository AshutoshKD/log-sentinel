import { clear, h } from './dom.js';
import { formatNumber } from '../format.js';

export function renderTemplates(root, templates) {
  clear(root);
  if (!templates.length) return root.append(h('div', { class: 'empty' }, 'No templates yet.'));
  const max = Math.max(...templates.map((t) => t.count), 1);
  templates.slice(0, 14).forEach((t) =>
    root.append(h('div', { class: 'tpl' },
      h('div', { class: 'tpl-bar', style: { width: `${(t.count / max) * 100}%` } }),
      h('span', { class: 'mono tpl-text' }, t.template), h('span', { class: 'sub' }, formatNumber(t.count)))));
}
