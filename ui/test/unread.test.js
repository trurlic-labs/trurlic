import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { unread } from '../logic/unread.js';

/** @import { Child } from '../logic/names.js' */

/**
 * A directory whose files the walk reaches, `bytes` of them none of whose
 * bytes were read and `imports` of them whose imports were not.
 * @param {{ bytes: number, imports: number }} unreadFiles
 * @returns {Child}
 */
function child({ bytes, imports }) {
  const none = { total: 0, broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 };
  return {
    address: 'src/kern', kind: 'directory', lines: { counted: 1, unread_files: bytes }, definitions: { all: 0, non_test: 0, unindexed_files: bytes },
    decisions: none, imports: { unresolved: 0, unread_files: imports }, edges: { siblings: [], outside: [] },
  };
}

test('a node of files of a kind no resolver reads says they are not read, where their imports count none', () => {
  deepEqual(unread(child({ bytes: 2, imports: 0 })), ['2 files not read']);
});

test('a node whose imports are not read says so before the files not read', () => {
  deepEqual(unread(child({ bytes: 1, imports: 3 })), ['imports of 3 files not read', '1 file not read']);
});

test('a node whose every file and import was read has no note', () => {
  deepEqual(unread(child({ bytes: 0, imports: 0 })), []);
});
