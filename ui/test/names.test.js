import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { marks, visible, written } from '../logic/names.js';

/** @import { Child } from '../logic/names.js' */

test('a character Unicode says reorders or hides text, or breaks a line, is shown as its code point', () => {
  equal(visible('a\u061Cb\u2060c\u{E0041}d\u202Ee\u2028f\u0007g'), 'a<U+061C>b<U+2060>c<U+E0041>d<U+202E>e<U+2028>f<U+0007>g');
});

test('a name of letters of any script is shown as it is', () => {
  equal(visible('caf\u00e9/\u03bb.rs'), 'caf\u00e9/\u03bb.rs');
});

test('a node is marked by its crate\'s name and standing, its module path where its path differs, and its target', () => {
  deepEqual(marks({ kind: 'directory', crate: { name: 'tree-sitter', standing: 'path_dependency' } }), ['crate tree-sitter', 'path dependency']);
  deepEqual(marks({ kind: 'directory', crate: { standing: 'workspace' }, module: {} }), ['crate', 'workspace', 'module']);
  deepEqual(marks({ kind: 'file', module: { path: ['moved', 'far'] }, target: 'test' }), ['module moved::far', 'test target']);
  deepEqual(marks({ kind: 'missing' }), ['missing']);
  deepEqual(marks({ kind: 'directory', crate: { name: 'app', standing: 'member' } }), ['crate app'], 'a member is marked by nothing more');
});

test('a node is written by its address\'s last segment, a directory ending in a slash', () => {
  const none = { total: 0, broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 };
  /** @param {string} address @param {Child['kind']} kind @returns {Child} */
  const child = (address, kind) => ({
    address, kind, lines: { counted: 0, unread_files: 0 }, definitions: { all: 0, non_test: 0, unindexed_files: 0 },
    decisions: none, imports: { unresolved: 0, unread_files: 0 }, edges: { siblings: [], outside: [] },
  });
  equal(written(child('src/store', 'directory')), 'store/');
  equal(written(child('src/lib.rs', 'file')), 'lib.rs');
  equal(written(child('old/gone', 'missing')), 'gone');
});
