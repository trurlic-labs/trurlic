// The code tree beside System and a file: the top level's nodes, and
// under each node of the shown node's chain, from the top down to it, its
// own; each a row with its mark, a crate's root, a module or its kind,
// its name as the map writes it, `undecided` where a rule leaves it so,
// a dot on a file the change under review touched, amber where code of it
// lies under no decision, and the signal of what waits under it; a level
// that is no result shows that answer in place of its rows, and a change
// that is no result shows it above them. Where a node stands in the frame
// is its chain too, a crumb for each node of it.

/** @import { Touch } from './change.js' */
/** @import { Child } from './logic/names.js' */
/** @import { Stop } from './logic/query.js' */
/** @import { Where } from './shell.js' */

import { h } from './dom.js';
import { countChip } from './glyph.js';
import { nameOf } from './logic/address.js';
import { visible, written } from './logic/names.js';
import { childHref, doorAt, href } from './logic/route.js';
import { signalOf } from './logic/state.js';
import { stopped } from './shell.js';

/** What a file's dot says, of the change under review. @type {Record<Touch, string>} */
const TOUCHED = {
  written: 'changed',
  uncovered: 'changed, with code no decision covers',
  unindexed: 'changed, with no index: none of its lines is judged',
};

/**
 * Where a node of the code tree stands in the frame: the System tab, the
 * top and a crumb for each node of `chain` by its name, each but the
 * last, the node shown, a door to that node ([`doorAt`]): the path.
 * @param {string[]} chain
 * @param {Array<Child[] | Stop>} levels the top's, then those of `chain`'s nodes, each read
 * @returns {Where}
 */
export function standing(chain, levels) {
  const top = { label: 'System', href: href({ place: 'system', node: null }) };
  const nodes = chain.map((at, depth) => {
    const label = visible(nameOf(at));
    const door = depth === chain.length - 1 ? null : doorAt(chain, levels, depth);
    return door === null ? { label } : { label, href: door };
  });
  return { tab: 'system', crumbs: chain.length === 0 ? [{ label: 'System' }] : [top, ...nodes] };
}

/**
 * The tree column: the rows of `levels`, the level of each node of
 * `chain` under that node's row, `chain`'s last node selected, each file
 * `change` touched dotted.
 * @param {string[]} chain the addresses from the top down to the node shown
 * @param {Array<Child[] | Stop>} levels the top's, then those of `chain`'s nodes, each read
 * @param {Map<string, Touch> | Stop} change the files the change touched, by path
 * @returns {HTMLElement}
 */
export function tree(chain, levels, change) {
  /**
   * @param {number} depth
   * @returns {HTMLElement[]}
   */
  const rows = (depth) => {
    const level = levels[depth] ?? [];
    return Array.isArray(level) ? level.flatMap((child) => row(child, depth)) : [stopped(level)];
  };
  /**
   * @param {Child} child
   * @param {number} depth
   * @returns {HTMLElement[]}
   */
  const row = (child, depth) => {
    const open = chain[depth] === child.address;
    const selected = open && depth === chain.length - 1;
    const signal = signalOf(child.decisions);
    const touch = change instanceof Map ? change.get(child.address) : undefined;
    const link = h('a', {
      class: `tr${selected ? ' sel' : open ? ' path' : ''}${child.decisions.total === 0 ? ' bare' : ''}`,
      href: childHref(child),
      'aria-current': selected ? 'page' : false,
    },
    h('span', { class: `kd k-${child.crate ? 'crate' : child.module ? 'module' : child.kind}`, 'aria-hidden': 'true' }),
    h('span', { class: 'tname' }, written(child)),
    child.undecided ? h('span', { class: 'und' }, 'undecided') : null,
    touch === undefined ? null : h('span', { class: `tdot ${touch}`, role: 'img', 'aria-label': TOUCHED[touch], title: TOUCHED[touch] }),
    signal ? countChip(signal.state, signal.count) : child.decisions.total === 0 ? h('span', { class: 'tnone', title: 'nothing decided' }) : null);
    link.style.setProperty('--d', String(depth));
    return open && levels[depth + 1] ? [link, ...rows(depth + 1)] : [link];
  };
  return h('nav', { class: 'tree', 'aria-label': 'The code tree' }, change instanceof Map ? null : stopped(change), rows(0));
}
