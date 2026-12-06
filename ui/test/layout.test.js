import { deepEqual, equal, ok } from 'node:assert/strict';
import { test } from 'node:test';

import { CELL, corners, labels, pathData, route } from '../logic/edges.js';
import { carries, columns, edgesOf, heights, place, rows } from '../logic/layout.js';
import { lanes, pinned, spans } from '../logic/margin.js';

/** @import { Box } from '../logic/layout.js' */
/** @import { Child } from '../logic/names.js' */
/** @import { Point } from '../logic/edges.js' */

/** @param {string} from @param {string} to */
const edge = (from, to) => ({ from, to });

test('a user sits above what it uses, and a tile used alone sits under its lowest user', () => {
  const height = heights(['cli', 'store', 'error', 'leaf'], [edge('cli', 'store'), edge('store', 'error'), edge('cli', 'leaf')]);
  deepEqual(Object.fromEntries(height), { cli: 2, store: 1, error: 0, leaf: 1 });
});

test('an edge that closes a cycle is set aside, so every tile has a row', () => {
  const height = heights(['a', 'b', 'c'], [edge('a', 'b'), edge('b', 'c'), edge('c', 'a')]);
  deepEqual([...height.values()].sort(), [0, 1, 2]);
});

test('a row wider than the board is split into rows in turn', () => {
  const layered = rows(['a', 'b', 'c', 'd', 'e'], [], 2);
  deepEqual(layered.map((row) => row.length), [2, 2, 1]);
});

test('rows are ordered by the mean place of their neighbours, which uncrosses two edges', () => {
  const layered = rows(['p', 'q', 'x', 'y'], [edge('p', 'y'), edge('q', 'x')], 4);
  const [top = [], low = []] = layered;
  equal(top.indexOf('p') < top.indexOf('q'), low.indexOf('y') < low.indexOf('x'));
});

test('a row is centred on the pitch, rows a fixed gap apart', () => {
  const board = place([['a', 'b'], ['c']], { tileWidth: 100, tileHeight: 30, columnGap: 40, rowGap: 30, pitch: 20 });
  deepEqual([board.width, board.height], [240, 90]);
  deepEqual(board.boxes.get('c'), { x: 80, y: 60, w: 100, h: 30 });
});

/**
 * Every grid cell the orthogonal runs between `points` pass through.
 * @param {Point[]} points
 * @returns {Point[]}
 */
function cells(points) {
  return points.slice(1).flatMap((point, at) => {
    const from = points[at] ?? point;
    const steps = Math.max(Math.abs(point[0] - from[0]), Math.abs(point[1] - from[1])) / CELL;
    return Array.from({ length: steps + 1 }, (_, n) => {
      /** @type {Point} */
      const cell = [from[0] + Math.sign(point[0] - from[0]) * n * CELL, from[1] + Math.sign(point[1] - from[1]) * n * CELL];
      return cell;
    });
  });
}

/**
 * Whether `point` lies inside `box`, its edges left out.
 * @param {Point} point
 * @param {Box} box
 */
const inside = (point, box) => point[0] > box.x && point[0] < box.x + box.w && point[1] > box.y && point[1] < box.y + box.h;

test('an edge goes around the tile between its ends, through no tile, from a bottom to a top', () => {
  const mid = { x: 100, y: 60, w: 100, h: 30 };
  const boxes = new Map([['top', { x: 100, y: 0, w: 100, h: 30 }], ['mid', mid], ['low', { x: 100, y: 120, w: 100, h: 30 }]]);

  const [routed] = route(boxes, [edge('top', 'low')], 'top', { width: 300, height: 150 });

  if (!routed) throw new Error('no route');
  deepEqual(routed.points[0], [150, 30]);
  deepEqual(routed.points.at(-1), [150, 120]);
  equal(cells(routed.points).some((point) => inside(point, mid)), false);
});

test('an edge to a tile with no box, a pill, is not routed, and the others are', () => {
  const boxes = new Map([['focus', { x: 0, y: 0, w: 100, h: 30 }], ['tile', { x: 0, y: 80, w: 100, h: 30 }]]);

  const routed = route(boxes, [edge('focus', 'pill'), edge('focus', 'tile')], 'focus', { width: 200, height: 110 });

  deepEqual(routed.map((one) => one.to), ['tile']);
});

test('a focused tile\'s edges out leave from ports in the order of their ends across the level', () => {
  const boxes = new Map([
    ['focus', { x: 100, y: 0, w: 120, h: 30 }],
    ['left', { x: 0, y: 80, w: 80, h: 30 }],
    ['right', { x: 240, y: 80, w: 80, h: 30 }],
  ]);
  const routed = route(boxes, [edge('focus', 'right'), edge('focus', 'left')], 'focus', { width: 320, height: 110 });
  const starts = new Map(routed.map((one) => [one.to, one.points[0]?.[0] ?? 0]));
  ok((starts.get('left') ?? 0) < (starts.get('right') ?? 0));
});

/** Three tiles, `a` above `b` and `c`, and an ordinary and a forbidden edge out of `a`. */
const fork = {
  boxes: new Map([['a', { x: 0, y: 0, w: 100, h: 30 }], ['b', { x: 0, y: 80, w: 100, h: 30 }], ['c', { x: 200, y: 80, w: 100, h: 30 }]]),
  edges: [edge('a', 'c'), { ...edge('a', 'b'), forbidden_names: 2 }],
  board: { width: 300, height: 110 },
};

test('at rest only the edges that sum names a rule forbids are routed', () => {
  const resting = route(fork.boxes, fork.edges, null, fork.board);

  deepEqual(resting.map((one) => [one.to, one.forbidden_names]), [['b', 2]]);
});

test('on focus the forbidden edges are routed before the focused tile\'s', () => {
  const focused = route(fork.boxes, fork.edges, 'a', fork.board);

  deepEqual(focused.map((one) => [one.to, one.forbidden_names]), [['b', 2], ['c', undefined]]);
});

/**
 * A dense chain at rest: three tiles in a column, each with a forbidden
 * edge to the next and to the one after.
 * @returns {ReturnType<typeof route>}
 */
function chain() {
  const boxes = new Map(['a', 'b', 'c', 'd'].map((id, at) => [id, { x: 0, y: at * 70, w: 240, h: 36 }]));
  const pairs = [['a', 'b'], ['a', 'c'], ['b', 'c'], ['b', 'd'], ['c', 'd']];
  return route(boxes, pairs.map(([from = '', to = '']) => ({ ...edge(from, to), forbidden_names: 10 })), null, { width: 300, height: 250 });
}

/**
 * Each step between two cells of `points`, by its two ends, the lower
 * first.
 * @param {Point[]} points
 * @returns {string[]}
 */
function steps(points) {
  const all = cells(points);
  return all.slice(1).flatMap((point, at) => {
    const from = all[at];
    if (!from || (from[0] === point[0] && from[1] === point[1])) return [];
    return [[from, point].map(String).sort().join(' ')];
  });
}

test('the forbidden edges that leave one side of a tile leave from ports apart', () => {
  const routed = chain();

  const starts = routed.filter((one) => one.from === 'a').map((one) => String(one.points[0]));

  equal(new Set(starts).size, 2);
});

test('on a dense chain no two forbidden edges run along one line', () => {
  const routed = chain();

  const counted = new Map();
  for (const one of routed) for (const step of new Set(steps(one.points))) counted.set(step, (counted.get(step) ?? 0) + 1);

  deepEqual([...counted.values()].filter((count) => count > 1), []);
});

test('a count is written nearest its edge\'s middle, clear of the counts written before it', () => {
  /** @type {Point[]} */
  const line = [[0, 0], [0, 100]];
  const [first, second] = labels([{ from: 'a', to: 'b', points: line }, { from: 'c', to: 'd', points: line }]);

  deepEqual(first, [0, 50]);
  ok(second && Math.abs(second[1] - 50) >= 20);
});

test('a path keeps its corners and rounds each', () => {
  deepEqual(corners([[0, 0], [0, 10], [0, 20], [10, 20], [20, 20]]), [[0, 0], [0, 20], [20, 20]]);
  equal(pathData([[0, 0], [0, 20], [20, 20]]), 'M0,0 L0,14 Q0,20 6,20 L20,20');
});

test('a decision\'s spans are the runs of consecutive ranges that list it', () => {
  const ranges = [
    { first_line: 1, last_line: 4, decisions: [{ decision: 'a' }] },
    { first_line: 5, last_line: 6, decisions: [{ decision: 'a' }, { decision: 'b' }] },
    { first_line: 7, last_line: 9, decisions: [] },
    { first_line: 10, last_line: 12, decisions: [{ decision: 'a' }] },
  ];
  deepEqual(Object.fromEntries(spans(ranges)), { a: [{ first: 1, last: 6 }, { first: 10, last: 12 }], b: [{ first: 5, last: 6 }] });
});

test('a rail takes the lowest lane free along it, the longest first where they start together', () => {
  const placed = lanes([{ first: 1, last: 3 }, { first: 10, last: 11 }, { first: 5, last: 6 }, { first: 1, last: 9 }]);
  deepEqual(placed.map((rail) => [rail.first, rail.last, rail.lane]), [[1, 9, 0], [1, 3, 1], [5, 6, 1], [10, 11, 0]]);
});

test('a note meeting the one above slides under it', () => {
  deepEqual(pinned([{ top: 0, height: 50 }, { top: 20, height: 30 }, { top: 200, height: 10 }], 6), [0, 56, 200]);
});

/**
 * A child of a level at `address` with `siblings`, its edges to the
 * other children.
 * @param {string} address
 * @param {Child['edges']['siblings']} siblings
 * @returns {Child}
 */
function child(address, siblings) {
  const none = { total: 0, broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 };
  return {
    address, kind: 'directory', lines: { counted: 0, unread_files: 0 }, definitions: { all: 0, non_test: 0, unindexed_files: 0 },
    decisions: none, imports: { unresolved: 0, unread_files: 0 }, edges: { siblings, outside: [] },
  };
}

test('a level\'s edges are those to a sibling that carry a dependency, an import, a crate\'s or a target\'s, or a name a rule forbids, each as given', () => {
  /** @param {number} count */
  const imports = (count) => ({ count, reexports: 1, test_only: false });
  const edges = edgesOf([
    child('src/a', [{ to: 'src/b', imports: imports(2) }, { to: 'src/c', imports: imports(0) }, { to: 'src/d', forbidden_names: 1 }]),
    child('Cargo.toml', [{ to: 'crates', dependencies: { normal: 1, dev: 0, build: 0 } }]),
    child('tests', [{ to: 'src', targets: 3 }]),
  ]);
  deepEqual(edges, [edge('src/a', 'src/b'), { ...edge('src/a', 'src/d'), forbidden_names: 1 }, edge('Cargo.toml', 'crates'), edge('tests', 'src')]);
});

test('a link carries a dependency by an import that is one, a crate\'s dependency, a target\'s library or a name a rule forbids, never by re-exports alone', () => {
  const reexports = { imports: { count: 0, reexports: 2, test_only: false } };
  deepEqual([
    carries({ imports: { count: 1, reexports: 0, test_only: true } }),
    carries(reexports),
    carries({ ...reexports, dependencies: { normal: 0, dev: 1, build: 0 } }),
    carries({ targets: 1 }),
    carries({ forbidden_names: 1 }),
    carries({}),
  ], [true, false, true, true, true, false]);
});

test('a row holds as many tiles as the board\'s width fits with their gaps, one at least', () => {
  const geometry = { tileWidth: 240, columnGap: 40 };
  deepEqual([columns(239, geometry), columns(240, geometry), columns(519, geometry), columns(520, geometry), columns(1232, geometry)], [1, 1, 1, 2, 4]);
});
