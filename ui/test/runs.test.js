import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { runs } from '../logic/runs.js';

test('consecutive items of one key are one run, in the order given', () => {
  const items = [['a', 1], ['a', 2], [undefined, 3], ['b', 4]];
  deepEqual(runs(items, ([key]) => key), [
    { key: 'a', items: [['a', 1], ['a', 2]] },
    { key: undefined, items: [[undefined, 3]] },
    { key: 'b', items: [['b', 4]] },
  ]);
});

test('a key that comes again after another starts a run of its own, never joined to the first', () => {
  const items = ['a', 'b', 'a'];
  deepEqual(runs(items, (item) => item).map((run) => run.key), ['a', 'b', 'a']);
});

test('no item is no run', () => {
  deepEqual(runs([], (item) => item), []);
});
