// The page's routes: the hash of each place and the route a hash names. A
// route names one node, a file, or a decision; where a node sits in the
// tree is the chain a command gives with it, never read from its address.

/** @import { Child } from './names.js' */

import { enterable } from './names.js';

/**
 * A route: the place, what it shows (a node's or a file's address, a
 * decision's name, none for the top), and a file's line.
 * @typedef {{ place: 'review' | 'decision' | 'system' | 'decisions' | 'file', target: string | null, line: number | null }} Route
 */

/** @type {ReadonlyArray<Route['place']>} */
const PLACES = ['review', 'decision', 'system', 'decisions', 'file'];

/**
 * The place `name` is, when it is one.
 * @param {string} name
 * @returns {Route['place'] | undefined}
 */
function placeNamed(name) {
  return PLACES.find((place) => place === name);
}

/**
 * The route `hash` names; Review for any other, a malformed escape among
 * them.
 * @param {string} hash
 * @returns {Route}
 */
export function parse(hash) {
  const [path = '', query = ''] = hash.replace(/^#\/?/, '').split('?');
  const slash = path.indexOf('/');
  const place = placeNamed(slash < 0 ? path : path.slice(0, slash));
  /** @type {Route} */
  const review = { place: 'review', target: null, line: null };
  if (!place) return review;
  let target = null;
  try {
    target = slash < 0 || slash === path.length - 1 ? null : decodeURIComponent(path.slice(slash + 1));
  } catch {
    return review;
  }
  const line = Number(/^line=(\d+)$/.exec(query)?.[1]);
  return { place, target, line: Number.isInteger(line) && line > 0 ? line : null };
}

/**
 * The hash of `place` showing `target`, none for the top, and of a file
 * at `line`.
 * @param {Route['place']} place
 * @param {string | null} target
 * @param {number | null} [line]
 * @returns {string}
 */
export function href(place, target, line = null) {
  const shown = target === null ? `#/${place}` : `#/${place}/${encodeURIComponent(target)}`;
  return line === null ? shown : `${shown}?line=${line}`;
}

/**
 * The hash of `child`: its level, or a file's place.
 * @param {Child} child
 * @returns {string}
 */
export function childHref(child) {
  return href(enterable(child) ? 'system' : 'file', child.address);
}
