import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { Lines } from '../logic/lines.js';
import { definitionAt, linesToDraw, stepTop, topOf } from '../logic/margin.js';

/** @import { MapFrameResult } from '../types/routes.js' */

/**
 * The classes of the line at position `at` of `lines`, `plain` while it
 * is shown plain.
 * @param {Lines} lines
 * @param {number} at
 * @returns {string}
 */
function classes(lines, at) {
  const shown = lines.shown(at);
  if (shown === null) return 'missing';
  if (shown.tokens === null) return 'plain';
  return shown.tokens.map(([cls]) => cls ?? '-').join('');
}

test('a window below one not come is plain until the window above it comes', () => {
  const lines = new Lines(4, 'python');

  lines.take(2, ['text', 'x = 1'], undefined);

  deepEqual([classes(lines, 2), classes(lines, 3)], ['plain', 'plain']);
});

test('a window above recolours the lines below it from what it leaves open', () => {
  const lines = new Lines(4, 'python');
  lines.take(2, ['text', 'end"""'], undefined);

  lines.take(0, ['x = 1', 'y = """doc'], undefined);

  deepEqual([classes(lines, 2), classes(lines, 3)], ['s', 's']);
});

test('a recolouring stops at the line that leaves open what it left before', () => {
  const lines = new Lines(3, 'python');
  lines.take(0, ['# a', 'x', 'y'], undefined);
  lines.tokens[2] = [['k', 'kept']];

  lines.take(0, ['# b', 'x'], undefined);

  deepEqual(lines.tokens[2], [['k', 'kept']]);
});

test('a line a window cut says how many bytes it lost', () => {
  const lines = new Lines(2, null);

  lines.take(0, ['abc'], 70_000);

  deepEqual(lines.shown(0), { text: 'abc', tokens: [[null, 'abc']], cut: 70_000 });
});

test('the lines after one a window cut stay plain, what its missing end leaves open being unknown', () => {
  const lines = new Lines(3, 'python');
  lines.take(0, ['s = """abc'], 70_000);

  lines.take(1, ['def f():', 'x'], undefined);

  equal(lines.shown(0)?.tokens === null, false);
  deepEqual([lines.shown(1)?.tokens, lines.shown(2)?.tokens], [null, null]);
});

test('a hole a scroll up opens is asked a window\'s length above the line that came after it', () => {
  const lines = new Lines(1000, null);
  lines.take(500, Array.from({ length: 100 }, () => 'x'), undefined);

  equal(lines.askFrom(480, 560, 100), 400);
  equal(lines.askFrom(10, 60, 100), 10);
  equal(lines.askFrom(480, 560, 0), 480);
  equal(lines.askFrom(500, 600, 100), undefined);
  equal(lines.askFrom(590, 700, 100), 600);
});

test('a step through the notes goes to the next note below the top line or the last above it', () => {
  const notes = [1, 10, 20];

  deepEqual([stepTop(notes, topOf(10), 1), stepTop(notes, topOf(10), -1), stepTop(notes, topOf(11), -1), stepTop(notes, topOf(20), 1), stepTop(notes, topOf(1), -1)],
    [topOf(20), topOf(1), topOf(10), undefined, undefined]);
});

test('two steps through the notes in a row go to the second note', () => {
  const notes = [10, 20, 30];

  const first = stepTop(notes, 0, 1) ?? 0;

  equal(stepTop(notes, first, 1), topOf(20));
});

test('a scroll that keeps the lines in view among those drawn draws nothing new', () => {
  const drawn = linesToDraw(null, 0, 400, 1000);

  equal(linesToDraw(drawn, topOf(30), 400, 1000), drawn);
});

test('a scroll past the lines drawn draws the lines in view and the overscan on each side', () => {
  const drawn = linesToDraw(null, 0, 400, 1000);

  deepEqual(linesToDraw(drawn, topOf(100), 400, 1000), { first: 59, last: 160 });
});

test('the strip names the innermost definition holding the line', () => {
  /** @type {MapFrameResult['definitions'][number]['kind']} */
  const kind = 'function';
  const definition = (/** @type {string} */ name, /** @type {number} */ first, /** @type {number} */ last) => ({ path: [name], kind, test: false, first_line: first, last_line: last });
  const definitions = [definition('outer', 1, 50), definition('inner', 10, 20), definition('after', 60, 70)];

  deepEqual([15, 30, 55].map((line) => definitionAt(definitions, line)?.path[0]), ['inner', 'outer', undefined]);
});
