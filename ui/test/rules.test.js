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

test('undecided names are about each cause with its count, in the order given', () => {
  const undecided = [{ cause: 'unknown_name', count: 3 }, { cause: 'unread_language', count: 1 }];
  deepEqual(about({ kind: 'undecided', severity: 'warning', undecided }), ['3 unknown_name', '1 unread_language']);
});
