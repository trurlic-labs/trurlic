// How a decision's state, its revised text, what holds it, an anchor's
// finding and a name that breaks a rule are drawn, the same on every
// place. A state has one glyph, colour and word; a revision's words are
// marked against the accepted text; what holds it is one word; a finding
// shows its kind, cause and repair, and a name its file, line and the
// node it names.

/** @import { State } from './logic/state.js' */
/** @import { CheckResult } from './types/routes.js' */

/** An anchor's finding, one shape on every route that gives one. @typedef {CheckResult['anchors'][number]['finding']} Finding */
/** A name that breaks a rule, one shape on every route that gives one. @typedef {NonNullable<CheckResult['rules'][number]['finding']['offence']>} Offence */

import { h } from './dom.js';
import { diff } from './logic/diff.js';
import { visible } from './logic/names.js';

/** Each state's glyph. @type {Record<State, string>} */
const GLYPH = { broken: 'X', unres: '?', ask: '!', rev: 'M', prop: 'P', acc: '\u00b7' };

/** Each state's word, of one decision. @type {Record<State, string>} */
export const WORD = {
  broken: 'broken',
  unres: 'does not resolve',
  ask: 'asks first',
  rev: 'revision',
  prop: 'proposed',
  acc: 'accepted',
};

/** Each state's count, of decisions: what a node's counts count. @type {Record<State, string>} */
export const COUNTED = {
  broken: 'broken',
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

/** The word of an accepted decision whose code the change under review touched. */
const CHANGED = 'accepted, its code changed';

/**
 * The chip of `state`, or, for an accepted decision whose code the change
 * under review touched (`touched`), `~`.
 * @param {State} state
 * @param {boolean} touched
 * @returns {HTMLElement}
 */
export function stateGlyph(state, touched) {
  if (state !== 'acc' || !touched) return glyph(state);
  return h('span', { class: 'g acc', role: 'img', 'aria-label': CHANGED, title: CHANGED }, '~');
}

/**
 * The chip of an accepted decision taken away: removed or merged, the
 * owner's answer waiting, or its file deleted.
 * @returns {HTMLElement}
 */
export function removalGlyph() {
  return h('span', { class: 'g gone', role: 'img', 'aria-label': 'taken away', title: 'taken away' }, 'D');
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

/**
 * The word of what holds a decision beyond its text, as its label gives
 * it: its proof's form, or, when nothing does, `on trust` beside an open
 * ring.
 * @param {'rule' | 'test' | undefined} word
 * @returns {HTMLElement}
 */
export function heldBy(word) {
  return word === undefined ? h('span', { class: 'hb trust' }, 'on trust') : h('span', { class: 'hb' }, word);
}

/**
 * A name that breaks a rule: the file and line that write it, then the
 * node it names, each through `visible`, as both are paths.
 * @param {Offence} offence
 * @returns {HTMLElement}
 */
export function offence(offence) {
  return h('span', { class: 'ofc' }, h('b', {}, `${visible(offence.file)}:${offence.line}`), ' names ',
    h('span', { class: 'mono' }, visible(offence.named)));
}

/**
 * An anchor's finding: its kind, its cause, and the repair a stale anchor
 * carries, the cause and the repair through `visible`, as a cause can name
 * a worktree's path and a repair is an anchor.
 * @param {Finding} finding
 * @returns {HTMLElement}
 */
export function findingOf(finding) {
  return h('span', { class: 'fd' }, h('b', {}, finding.kind), visible(finding.cause),
    finding.repair ? h('span', { class: 'rp' }, `repair: ${visible(finding.repair)}`) : null);
}
