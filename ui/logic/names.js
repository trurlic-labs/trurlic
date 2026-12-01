// How the page writes a name the code tree or a file gives: each control,
// line break and character Unicode says reorders or hides text shown as
// its code point, so a name reads as it is spelled; a directory ends in
// `/`; what a node is beside its path is written as marks.

/** @import { MapResult } from '../types/routes.js' */

import { nameOf } from './address.js';

/** @typedef {MapResult['children'][number]} Child */
/** @typedef {MapResult['holder']} Roles */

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

/** Whether a node of each kind opens as a level, its door: a directory and a missing node, whose decisions its level lists; a file opens its frame. @type {Record<Child['kind'], boolean>} */
const HOLDS = { directory: true, missing: true, file: false };

/**
 * Whether `child` opens as a level: all but a file.
 * @param {Child} child
 * @returns {boolean}
 */
export function enterable(child) {
  return HOLDS[child.kind];
}

/**
 * The name the map writes of `child`, through `visible`: a directory ends
 * in `/`.
 * @param {Child} child
 * @returns {string}
 */
export function written(child) {
  const name = visible(nameOf(child.address));
  return child.kind === 'directory' ? `${name}/` : name;
}

/** How a crate's standing is marked; a member is the project's own, marked by nothing more. @type {Record<NonNullable<Roles['crate']>['standing'], string | null>} */
const STANDING = { member: null, path_dependency: 'path dependency', workspace: 'workspace', not_a_manifest: 'not a manifest', unread: 'manifest unread' };

/**
 * The marks of what a node is beside its path, each as the map writes it:
 * a missing node as missing, a crate's root by its name and standing, a
 * module by its path where the node's path does not spell it, a target's
 * root by its kind.
 * @param {Roles} roles
 * @returns {string[]}
 */
export function marks(roles) {
  const { crate, module, target } = roles;
  const crateMarks = crate ? [crate.name === undefined ? 'crate' : `crate ${visible(crate.name)}`, STANDING[crate.standing]] : [];
  const moduleMark = module ? (module.path ? `module ${visible(module.path.join('::'))}` : 'module') : null;
  const targetMark = target ? `${target} target` : null;
  const missing = roles.kind === 'missing' ? 'missing' : null;
  return [missing, ...crateMarks, moduleMark, targetMark].filter((mark) => mark !== null);
}
