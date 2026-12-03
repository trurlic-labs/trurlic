import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { CONTEXT, Rows, changedLines } from '../logic/fold.js';

/**
 * Each row of `rows`, a line as its number, a fold as `first-last`.
 * @param {Rows} rows
 * @returns {string[]}
 */
function shown(rows) {
  return Array.from({ length: rows.length }, (_, at) => {
    const row = rows.row(at);
    return 'line' in row ? String(row.line) : `${row.first}-${row.last}`;
  });
}

test('with no hunks every line is its own row', () => {
  const rows = new Rows(3, null);

  deepEqual(shown(rows), ['1', '2', '3']);
  equal(rows.of(3), 2);
});

test('a hunk keeps its lines and the context around it, and the stretches beside it fold', () => {
  const rows = new Rows(20, [{ start: 10, count: 2 }]);

  const first = 10 - CONTEXT;
  const last = 11 + CONTEXT;
  deepEqual(shown(rows), [`1-${first - 1}`, ...Array.from({ length: last - first + 1 }, (_, at) => String(first + at)), `${last + 1}-20`]);
  equal(rows.of(1), 0);
  equal(rows.of(first - 1), 0);
  equal(rows.of(10), 10 - first + 1);
  equal(rows.of(20), rows.length - 1);
  equal(rows.firstLine(0), 1);
});

test('two hunks whose context meets keep one stretch, and a hunk that takes lines out keeps the line it took them before', () => {
  const rows = new Rows(30, [{ start: 5, count: 1 }, { start: 5 + 2 * CONTEXT + 1, count: 1 }, { start: 25, count: 0 }]);

  const kept = shown(rows).filter((row) => !row.includes('-'));
  equal(kept.length, (4 * CONTEXT + 2) + (2 * CONTEXT + 1));
  equal(shown(rows).filter((row) => row.includes('-')).length, 3);
  equal(shown(rows).includes('25'), true);
});

test('the lines a hunk wrote and those of its uncovered runs are marked, and no other', () => {
  const marked = changedLines([{ start: 3, count: 2, uncovered: [{ start: 4, count: 1 }] }, { start: 9, count: 0, uncovered: [] }]);

  deepEqual([...marked.written], [3, 4]);
  deepEqual([...marked.uncovered], [4]);
});
