// The code tree beside System and a file: the top level's nodes, and
// under each node of the chain a command gives, from the top down to the
// node shown, its own; each a row with its kind's mark, its name as the
// map writes it and the signal of what waits under it; a level that is no
// result shows that answer in place of its rows. Where a node stands in
// the frame is its chain too, a crumb for each node of it.

/** @import { Child } from './logic/names.js' */
/** @import { Stop } from './api.js' */
/** @import { Where } from './shell.js' */
/** @import { Route } from './logic/route.js' */

import { h } from './dom.js';
import { countChip } from './glyph.js';
import { written } from './logic/names.js';
import { childHref, href } from './logic/route.js';
import { signalOf } from './logic/state.js';
import { stopped } from './shell.js';

/**
 * Where a node of the code tree stands in the frame: the System tab and a
 * crumb for each node of `chain`, by its name in `names` or its address,
 * the last opening `last`.
 * @param {string[]} chain
 * @param {Map<string, string>} names
 * @param {'system' | 'file'} last
 * @returns {Where}
 */
export function standing(chain, names, last) {
  /** @param {string} at @param {number} depth @returns {Route} */
  const route = (at, depth) => (depth === chain.length - 1 && last === 'file' ? { place: 'file', file: at, line: null } : { place: 'system', node: at });
  const crumbs = chain.map((at, depth) => ({ label: names.get(at) ?? at, href: href(route(at, depth)) }));
  return { tab: 'system', crumbs: [{ label: 'System', href: href({ place: 'system', node: null }) }, ...crumbs] };
}

/**
 * The tree column: the rows of `levels`, the level of each node of
 * `chain` under that node's row, `chain`'s last node selected.
 * @param {string[]} chain the addresses from the top down to the node shown
 * @param {Array<Child[] | Stop>} levels the top's, then those of `chain`'s nodes, each read
 * @returns {HTMLElement}
 */
export function tree(chain, levels) {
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
    const link = h('a', {
      class: `tr${selected ? ' sel' : open ? ' path' : ''}${child.decisions.total === 0 ? ' bare' : ''}`,
      href: childHref(child),
      'aria-current': selected ? 'page' : false,
    },
    h('span', { class: `kd k-${child.kind}`, 'aria-hidden': 'true' }),
    h('span', { class: 'tname' }, written(child)),
    signal ? countChip(signal.state, signal.count) : child.decisions.total === 0 ? h('span', { class: 'tnone', title: 'nothing decided' }) : null);
    link.style.setProperty('--d', String(depth));
    return open && levels[depth + 1] ? [link, ...rows(depth + 1)] : [link];
  };
  return h('nav', { class: 'tree', 'aria-label': 'The code tree' }, rows(0));
}
