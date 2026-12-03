// The page's routes: the hash of each place and the route a hash names,
// the address bar's one part the page reads. A route names one node or
// file by its address, or a decision; where a node sits in the tree is
// read from its address by `address.js` alone.

/** @import { Child } from './names.js' */
/** @import { Stop } from './query.js' */

import { ROOT } from './address.js';
import { enterable } from './names.js';
import { exhausted } from './state.js';

/**
 * A route: Review; a decision, by name; a node's map or its decisions,
 * the top for `null`; a file, at a line or at none, whole or its changes
 * only.
 * @typedef {{ place: 'review' } | { place: 'decision', name: string } | { place: 'system' | 'decisions', node: string | null } | { place: 'file', file: string, line: number | null, changes: boolean }} Route
 */

/** @type {Route} */
const REVIEW = { place: 'review' };

/**
 * The route `hash` names; Review for any other, a malformed escape and a
 * decision or a file with no name among them.
 * @param {string} hash
 * @returns {Route}
 */
export function parse(hash) {
  const [path = '', query = ''] = hash.replace(/^#\/?/, '').split('?');
  const slash = path.indexOf('/');
  const place = slash < 0 ? path : path.slice(0, slash);
  /** @type {string | null} */
  let target;
  try {
    target = slash < 0 || slash === path.length - 1 ? null : decodeURIComponent(path.slice(slash + 1));
  } catch {
    return REVIEW;
  }
  switch (place) {
    case 'system':
    // The code root has one route, its address none.
    case 'decisions': return { place, node: target === ROOT ? null : target };
    case 'decision': return target === null ? REVIEW : { place, name: target };
    case 'file': {
      const parts = query.split('&');
      const line = Number(parts.map((part) => /^line=(\d+)$/.exec(part)?.[1]).find((at) => at !== undefined));
      const changes = parts.includes('changes');
      return target === null ? REVIEW : { place, file: target, line: Number.isInteger(line) && line > 0 ? line : null, changes };
    }
    default: return REVIEW;
  }
}

/**
 * The address the page stands at, its path and its hash, without the
 * query that holds the token of the address `trurlic ui` printed; `null`
 * where it has no query. No route is read from a query.
 * @param {{ pathname: string, search: string, hash: string }} location
 * @returns {string | null}
 */
export function withoutQuery({ pathname, search, hash }) {
  return search === '' ? null : `${pathname}${hash}`;
}

/**
 * The hash of `route`.
 * @param {Route} route
 * @returns {string}
 */
export function href(route) {
  switch (route.place) {
    case 'review': return '#/review';
    case 'decision': return `#/decision/${encodeURIComponent(route.name)}`;
    case 'system':
    case 'decisions': return route.node === null ? `#/${route.place}` : `#/${route.place}/${encodeURIComponent(route.node)}`;
    case 'file': {
      const query = [route.line === null ? null : `line=${route.line}`, route.changes ? 'changes' : null].filter((part) => part !== null);
      const shown = `#/file/${encodeURIComponent(route.file)}`;
      return query.length === 0 ? shown : `${shown}?${query.join('&')}`;
    }
    default: return exhausted(route);
  }
}

/**
 * The hash of `child`: its level, or a file's place.
 * @param {Child} child
 * @returns {string}
 */
export function childHref(child) {
  return href(enterable(child) ? { place: 'system', node: child.address } : { place: 'file', file: child.address, line: null, changes: false });
}

/**
 * The door of the node at `chain[depth]`: the hash its kind opens it by,
 * as `levels[depth]`, the level that lists it, gives its kind; `null`
 * where that level was not read or lists no such node. Every crumb and
 * every way up opens a node through it.
 * @param {string[]} chain
 * @param {Array<Child[] | Stop>} levels the top's, then each node of `chain`'s but the last, each read
 * @param {number} depth
 * @returns {string | null}
 */
export function doorAt(chain, levels, depth) {
  const level = levels[depth];
  const child = Array.isArray(level) ? level.find((listed) => listed.address === chain[depth]) : undefined;
  return child ? childHref(child) : null;
}

/**
 * Where `esc` goes from the node at the end of `chain`: the door of the
 * node above it, the top's for a node of the top level; `null` where that
 * node's kind is not known.
 * @param {string[]} chain
 * @param {Array<Child[] | Stop>} levels as `doorAt` reads them
 * @returns {string | null}
 */
export function upFrom(chain, levels) {
  return chain.length < 2 ? href({ place: 'system', node: null }) : doorAt(chain, levels, chain.length - 2);
}
