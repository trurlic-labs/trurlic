// Go to: a search of the code tree's names and paths, its first page in
// the command's rank, each hit a door to its node, or to its file at the
// line of a definition. A query is asked when it is sent, `enter`.

/** @import { MapSearchResult } from './types/routes.js' */

import { ask } from './api.js';
import { byId, h } from './dom.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { stopped } from './shell.js';

/** @typedef {MapSearchResult['hits'][number]} Hit */

/** The place a hit of each kind opens. @type {Record<Hit['kind'], 'system' | 'file'>} */
const PLACE = { directory: 'system', missing: 'system', file: 'file', definition: 'file' };

/**
 * The address of `hit`, a node's.
 * @param {Hit} hit
 * @returns {string}
 */
function addressOf(hit) {
  if (hit.address === undefined) throw new Error(`search gave a ${hit.kind} hit with no address`);
  return hit.address;
}

/**
 * Where `hit` goes: a node's place, or its file at the definition.
 * @param {Hit} hit
 * @returns {string}
 */
function hitHref(hit) {
  if (hit.definition) return href({ place: 'file', file: hit.definition.file, line: hit.definition.first_line, changes: false });
  const address = addressOf(hit);
  return href(PLACE[hit.kind] === 'file' ? { place: 'file', file: address, line: null, changes: false } : { place: 'system', node: address });
}

/** Open the dialog, its field focused. */
export function openGoto() {
  byId('goto', HTMLDialogElement).showModal();
  byId('goto-query', HTMLInputElement).select();
}

/** How many queries were sent: an answer to one before the last is dropped. */
let sent = 0;

/**
 * The hits of `query`, each a link; how many more the command left out.
 * @param {string} query
 */
async function search(query) {
  const turn = ++sent;
  const results = byId('goto-results', HTMLElement);
  const answer = await ask('/api/map/search', { query });
  if (turn !== sent) return;
  if (answer.kind !== 'result') {
    results.replaceChildren(stopped(answer));
    return;
  }
  const { hits, omitted } = answer.result;
  const close = () => byId('goto', HTMLDialogElement).close();
  results.replaceChildren(h('div', {},
    hits.map((hit) => h('a', { class: 'opt', href: hitHref(hit), on: { click: close } },
      h('span', { class: `kd k-${hit.definition?.kind ?? hit.kind}`, 'aria-hidden': 'true' }),
      h('span', { class: 't mono' }, visible(hit.definition ? hit.definition.path.join('::') : addressOf(hit))),
      h('span', { class: 'r' }, hit.definition ? `line ${hit.definition.first_line}` : hit.kind))),
    hits.length === 0 ? h('p', { class: 'empty-r' }, 'Nothing has that name or path') : null,
    omitted ? h('p', { class: 'empty-r' }, `${omitted} more: a longer query narrows them`) : null));
  results.querySelector('a')?.focus();
}

byId('goto-form', HTMLFormElement).addEventListener('submit', (event) => {
  event.preventDefault();
  const query = byId('goto-query', HTMLInputElement).value;
  if (query !== '') search(query);
});

byId('goto-results', HTMLElement).addEventListener('keydown', (event) => {
  const links = [...byId('goto-results', HTMLElement).querySelectorAll('a')];
  const at = links.findIndex((link) => link === document.activeElement);
  const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  if (step === 0 || at < 0) return;
  links[Math.min(links.length - 1, Math.max(0, at + step))]?.focus();
  event.preventDefault();
});
