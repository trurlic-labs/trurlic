// How the page writes a name the code tree or a file gives: each control,
// line break and character Unicode says reorders or hides text shown as
// its code point, so a name reads as it is spelled; a node that holds
// others ends in `/`.

/** @import { MapResult } from '../types/routes.js' */

/** @typedef {MapResult['children'][number]} Child */

/** The characters a name shows as their code. */
const HIDDEN = /[\p{Cc}\p{Zl}\p{Zp}\p{Bidi_Control}\p{Default_Ignorable_Code_Point}]/gu;

/**
 * `name` with each character of `HIDDEN` shown as its code point.
 * @param {string} name
 * @returns {string}
 */
export function visible(name) {
  return name.replace(HIDDEN, (char) => `<U+${char.codePointAt(0)?.toString(16).toUpperCase().padStart(4, '0')}>`);
}

/** Whether a node of each kind holds nodes a level lists. @type {Record<Child['kind'], boolean>} */
const HOLDS = { crate: true, outside_crates: true, module: true, directory: true, file: false };

/**
 * Whether `child` holds nodes a level lists: all but a file.
 * @param {Child} child
 * @returns {boolean}
 */
export function enterable(child) {
  return HOLDS[child.kind];
}

/**
 * The name the map writes of `child`, through `visible`: a node that
 * holds others ends in `/`.
 * @param {Child} child
 * @returns {string}
 */
export function written(child) {
  const name = visible(child.name);
  return enterable(child) ? `${name}/` : name;
}
