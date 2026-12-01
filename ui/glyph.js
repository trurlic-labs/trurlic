// How a decision's state and its revised text are drawn, the same on every
// place: one glyph, colour and word per state, and a revision's words
// marked against the accepted text.

/** @import { State } from './logic/state.js' */

import { h } from './dom.js';
import { diff } from './logic/diff.js';

/** Each state's glyph. @type {Record<State, string>} */
const GLYPH = { unres: '?', ask: '!', rev: 'M', prop: 'P', acc: '\u00b7' };

/** Each state's word, of one decision. @type {Record<State, string>} */
export const WORD = {
  unres: 'does not resolve',
  ask: 'asks first',
  rev: 'revision',
  prop: 'proposed',
  acc: 'accepted',
};

/** Each state's count, of decisions: what a node's counts count. @type {Record<State, string>} */
export const COUNTED = {
  unres: 'decisions not resolving',
  ask: 'ask first',
  rev: 'revisions',
  prop: 'proposed',
  acc: 'accepted',
};

/**
 * The chip of `state`, which a reader of the page hears as its word.
 * @param {State} state
 * @returns {HTMLElement}
 */
export function glyph(state) {
  return h('span', { class: `g ${state}`, role: 'img', 'aria-label': WORD[state], title: WORD[state] }, GLYPH[state]);
}

/**
 * The chip of `state` beside its word, which a reader hears alone.
 * @param {State} state
 * @returns {HTMLElement}
 */
export function bareGlyph(state) {
  return h('span', { class: `g ${state}`, 'aria-hidden': 'true' }, GLYPH[state]);
}

/**
 * A count in a state's chip: the glyph, then the count, of decisions.
 * @param {State} state
 * @param {number} count
 * @returns {HTMLElement}
 */
export function countChip(state, count) {
  return h('span', { class: `mch ${state}`, title: `${count} ${COUNTED[state]}` },
    h('i', { 'aria-hidden': 'true' }, GLYPH[state]), String(count));
}

/**
 * `after` with the words it adds and the words of `before` it drops
 * marked: `<ins>` and `<del>`, each holding its text as text, a space
 * between two runs.
 * @param {string} before
 * @param {string} after
 * @returns {Array<Node | string>}
 */
export function marked(before, after) {
  return diff(before, after).flatMap((part, at) => {
    const run = part.op === 'same' ? part.text : h(part.op, {}, part.text);
    return at === 0 ? [run] : [' ', run];
  });
}
