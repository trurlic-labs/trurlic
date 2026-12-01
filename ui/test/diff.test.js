import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { MAX_CELLS, diff } from '../logic/diff.js';

test('a changed run gives its dropped words before its added ones, between the runs kept', () => {
  deepEqual(diff('a store holds the graph', 'a store keeps the whole graph'), [
    { op: 'same', text: 'a store' },
    { op: 'del', text: 'holds' },
    { op: 'ins', text: 'keeps' },
    { op: 'same', text: 'the' },
    { op: 'ins', text: 'whole' },
    { op: 'same', text: 'graph' },
  ]);
});

test('two texts alike are one run, however their spaces fall', () => {
  deepEqual(diff('one  two\nthree', 'one two three'), [{ op: 'same', text: 'one two three' }]);
});

test('texts past the table drop the old words whole and add the new', () => {
  const long = Array.from({ length: Math.ceil(Math.sqrt(MAX_CELLS)) + 1 }, (_, n) => `w${n}`).join(' ');
  deepEqual(diff(long, `${long} more`).map((part) => part.op), ['del', 'ins']);
});

test('of two words swapped, the first is dropped and comes back after the one kept', () => {
  deepEqual(diff('a b', 'b a'), [
    { op: 'del', text: 'a' },
    { op: 'same', text: 'b' },
    { op: 'ins', text: 'a' },
  ]);
});
