// The code tree beside System and a file: the top level's nodes, and
// under each node of the chain a command gives, from the top down to the
// node shown, its own; each a row with its kind's mark, its name as the
// map writes it and the signal of what waits under it. The levels are
// read to their end, as the tree shows every node of them.

/** @import { MapResult } from './types/routes.js' */
/** @import { Pages } from './pages.js' */

import { h, visible } from './dom.js';
import { countChip, signalOf } from './glyph.js';
import { afterLevel, readAll } from './pages.js';
import { href } from './route.js';

/** @typedef {MapResult['children'][number]} Child */

/** Whether a node of each kind holds nodes a level lists. @type {Record<Child['kind'], boolean>} */
const HOLDS = { crate: true, outside_crates: true, module: true, directory: true, file: false };

/**
 * The level below the node at `node`, the top for `null`, every page.
 * @param {string | null} node
 * @returns {Promise<Pages<'/api/map'>>}
 */
export function readLevel(node) {
  return readAll('/api/map', node === null ? {} : { node }, afterLevel);
}

/**
 * The levels the tree shows beside a node whose chain's holders are
 * `holders`: the top's, then each holder's, `null` for one that did not
 * read; and the name of each node they list, by address.
 * @param {string[]} holders
 * @returns {Promise<{ levels: Array<Child[] | null>, names: Map<string, string> }>}
 */
export async function readLevels(holders) {
  const reads = await Promise.all([null, ...holders].map(readLevel));
  const levels = reads.map((read) => (read.kind === 'result' ? read.results.flatMap((page) => page.children) : null));
  const names = new Map(levels.flatMap((level) => level ?? []).map((child) => [child.address, written(child)]));
  return { levels, names };
}

/**
 * The name the map writes of `child`, every name through [`visible`]: a
 * node that holds others ends in `/`.
 * @param {Child} child
 * @returns {string}
 */
export function written(child) {
  const name = visible(child.name);
  return HOLDS[child.kind] ? `${name}/` : name;
}

/**
 * Whether `child` holds nodes a level lists: all but a file.
 * @param {Child} child
 * @returns {boolean}
 */
export function enterable(child) {
  return HOLDS[child.kind];
}

/**
 * The hash of `child`: its level, or a file's place.
 * @param {Child} child
 * @returns {string}
 */
export function childHref(child) {
  return href(enterable(child) ? 'system' : 'file', child.address);
}

/**
 * The tree column: the rows of `levels`, the level of each node of
 * `chain` under that node's row, `chain`'s last node selected.
 * @param {string[]} chain the addresses from the top down to the node shown
 * @param {Array<Child[] | null>} levels the top's, then those of `chain`'s nodes, each read
 * @returns {HTMLElement}
 */
export function tree(chain, levels) {
  /**
   * @param {number} depth
   * @returns {HTMLElement[]}
   */
  const rows = (depth) => (levels[depth] ?? []).flatMap((child) => {
    const open = chain[depth] === child.address;
    const selected = open && depth === chain.length - 1;
    const signal = signalOf(child.decisions);
    const row = h('a', {
      class: `tr${selected ? ' sel' : open ? ' path' : ''}${child.decisions.total === 0 ? ' bare' : ''}`,
      href: childHref(child),
      'aria-current': selected ? 'page' : false,
    },
    h('span', { class: `kd k-${child.kind}`, 'aria-hidden': 'true' }),
    h('span', { class: 'tname' }, written(child)),
    signal ? countChip(signal.state, signal.count) : child.decisions.total === 0 ? h('span', { class: 'tnone', title: 'nothing decided' }) : null);
    row.style.setProperty('--d', String(depth));
    return open && levels[depth + 1] ? [row, ...rows(depth + 1)] : [row];
  });
  return h('nav', { class: 'tree', 'aria-label': 'The code tree' }, rows(0));
}
