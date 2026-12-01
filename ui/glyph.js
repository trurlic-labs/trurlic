// The states a decision is drawn in, one glyph, colour and word each, the
// same on every place. A command says each fact a state stands for: its
// status, whether it asks first, whether it is a revision, how many of
// its anchors do not resolve. This file draws the first of them in the
// design's fixed order, does not resolve, ask first, revised, proposed,
// then accepted, and computes none.

import { h } from './dom.js';

/** @typedef {'unres' | 'ask' | 'rev' | 'prop' | 'acc'} State */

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
 * What a command says of one decision.
 * @typedef {{ status: 'proposed' | 'accepted', asks_first: boolean, revised: boolean, anchors_not_resolving: number }} Marks
 */

/**
 * The state `decision` is drawn in. An anchor that does not resolve is
 * drawn whatever the status; asking first and a revision only on a
 * proposal, which waits for the owner.
 * @param {Marks} decision
 * @returns {State}
 */
export function stateOf(decision) {
  if (decision.anchors_not_resolving > 0) return 'unres';
  switch (decision.status) {
    case 'accepted': return 'acc';
    case 'proposed': return decision.asks_first ? 'ask' : decision.revised ? 'rev' : 'prop';
    default: return exhausted(decision.status);
  }
}

/**
 * What no value reaches: a status a later schema adds fails the type
 * check here.
 * @param {never} value
 * @returns {never}
 */
export function exhausted(value) {
  throw new Error(`no case for ${String(value)}`);
}

/**
 * What a command counts of the decisions in a node.
 * @typedef {{ total: number, proposed: number, asks_first: number, revised: number, decisions_not_resolving: number }} Counts
 */

/**
 * The state a node's counts draw, with its count: the first state whose
 * count the command gives above zero; `null` when nothing waits.
 * @param {Counts} counts
 * @returns {{ state: State, count: number } | null}
 */
export function signalOf(counts) {
  /** @type {Array<[State, number]>} */
  const order = [['unres', counts.decisions_not_resolving], ['ask', counts.asks_first], ['rev', counts.revised], ['prop', counts.proposed]];
  const first = order.find(([, count]) => count > 0);
  return first ? { state: first[0], count: first[1] } : null;
}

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
