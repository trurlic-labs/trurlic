// The page's routes: the hash of each place and the route a hash names. A
// route names one node, a file, or a decision; where a node sits in the
// tree is the chain a command gives with it, never read from its address.

/** @import { Child } from './names.js' */

import { enterable } from './names.js';
import { exhausted } from './state.js';

/**
 * A route: Review; a decision, by name; a node's map or its decisions,
 * the top for `null`; a file, at a line or at none.
 * @typedef {{ place: 'review' } | { place: 'decision', name: string } | { place: 'system' | 'decisions', node: string | null } | { place: 'file', file: string, line: number | null }} Route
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
    case 'decisions': return { place, node: target };
    case 'decision': return target === null ? REVIEW : { place, name: target };
    case 'file': {
      const line = Number(/^line=(\d+)$/.exec(query)?.[1]);
      return target === null ? REVIEW : { place, file: target, line: Number.isInteger(line) && line > 0 ? line : null };
    }
    default: return REVIEW;
  }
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
      const shown = `#/file/${encodeURIComponent(route.file)}`;
      return route.line === null ? shown : `${shown}?line=${route.line}`;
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
  return href(enterable(child) ? { place: 'system', node: child.address } : { place: 'file', file: child.address, line: null });
}
