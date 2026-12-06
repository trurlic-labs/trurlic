import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { about, more, undecidedAbout } from '../logic/rules.js';

/** @import { StatusResult } from '../types/routes.js' */
/** @typedef {NonNullable<NonNullable<NonNullable<StatusResult['decision']>['rules']>['governing']>} Judgment */

test('an offence is about its file and line, the node it names and the judged node', () => {
  const offence = { file: 'src/c.rs', line: 2, named: 'src/b.rs', node: 'src' };
  deepEqual(about({ kind: 'broken', severity: 'error', offence }), ['src/c.rs:2', 'names src/b.rs', 'judged src']);
});

test('an unresolved entry is about the entry', () => {
  deepEqual(about({ kind: 'unresolved_entry', severity: 'note', entry: 'src/gone' }), ['src/gone']);
});

test('an undecided name is about its file and line, the name it writes, the judged node and the cause', () => {
  const undecided = { file: 'src/c.rs', line: 4, name: 'crate::sys::f', node: 'src', cause: 'unknown_name' };
  deepEqual(about({ kind: 'undecided', severity: 'warning', undecided }), ['src/c.rs:4', 'writes crate::sys::f', 'judged src', 'unknown_name']);
});

test('a file whose names are all unknown is about the file, the judged node and the cause', () => {
  const undecided = { file: 'scripts/tool.py', node: 'scripts', cause: 'unread_language' };
  deepEqual(about({ kind: 'undecided', severity: 'warning', undecided }), ['scripts/tool.py', 'judged scripts', 'unread_language']);
});

test('a judgment counts the names that break its rule and the names it cannot judge apart', () => {
  const undecided = { file: 'src/user.rs', line: 3, name: 'crate::sys::f0', node: 'src/user.rs', cause: 'unknown_name' };
  /** @type {Judgment} */
  const judgment = {
    result: 'broken',
    offences: [{ file: 'src/user.rs', line: 2, named: 'src/other_mod.rs', node: 'src/user.rs' }],
    unresolved_entries: [],
    undecided: [undecided],
    undecided_omitted: 40,
  };
  deepEqual([more(judgment.offences_omitted), more(judgment.undecided_omitted)], [null, '40 more: `trurlic check` lists every one']);
  deepEqual(undecidedAbout(undecided), ['src/user.rs:3', 'writes crate::sys::f0', 'judged src/user.rs', 'unknown_name']);
});
