import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { about } from '../logic/rules.js';

test('an offence is about its file and line, the node it names and the judged node', () => {
  const offence = { file: 'src/c.rs', line: 2, named: 'src/b.rs', node: 'src' };
  deepEqual(about({ kind: 'broken', severity: 'error', offence }), ['src/c.rs:2', 'names src/b.rs', 'judged src']);
});

test('an unknown entry is about the entry', () => {
  deepEqual(about({ kind: 'unknown_node', severity: 'note', entry: 'src/gone' }), ['src/gone']);
});

test('an undecided name is about its file and line, the name it writes, the judged node and the cause', () => {
  const undecided = { file: 'src/c.rs', line: 4, name: 'crate::sys::f', node: 'src', cause: 'unknown_name' };
  deepEqual(about({ kind: 'undecided', severity: 'warning', undecided }), ['src/c.rs:4', 'writes crate::sys::f', 'judged src', 'unknown_name']);
});

test('a file whose names are all unknown is about the file, the judged node and the cause', () => {
  const undecided = { file: 'scripts/tool.py', node: 'scripts', cause: 'unread_language' };
  deepEqual(about({ kind: 'undecided', severity: 'warning', undecided }), ['scripts/tool.py', 'judged scripts', 'unread_language']);
});
