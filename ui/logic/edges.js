// The routes of the edges a map draws: those that sum names a rule
// forbids, at rest and on focus, and the focused tile's, never a whole
// level's. Each edge is a shortest path on a grid of `CELL` pixels around
// the tiles, a margin kept. A bend and a cell another edge crosses each
// cost more than a step, and a run along a line another edge runs on far
// more, so two edges run a cell apart rather than on one line. A
// forbidden edge is routed first, so the focused tile's edges go around
// it. An edge leaves the bottom of a tile and enters the top of a
// tile below it (the top of one above it and the bottom of one beside it
// the other way about). The edges that leave one side of a tile leave
// from ports in the order of their ends across the level, and the
// forbidden edges that enter one side enter by ports in the order of
// theirs; the focused tile's other edges in share one port after them.
// The count of a forbidden edge is written where its path passes nearest
// its middle clear of the counts written before. The drawing is
// orthogonal, each corner rounded at `RADIUS`, its end an arrowhead.

/** @import { Box, Edge } from './layout.js' */

/** The grid's pitch, in pixels. */
export const CELL = 10;

/** A corner's radius, in pixels. */
const RADIUS = 6;

/**
 * What a step, a bend, a cell an earlier edge crosses and a run along
 * the line of an earlier edge cost.
 */
const STEP = 1;
const BEND = 4;
const SHARED = 3;
const ALONG = 24;

/** How far apart two counts are written across, and down, in pixels. */
const LABEL_ACROSS = 3 * CELL;
const LABEL_DOWN = 2 * CELL;

/** The four ways a path goes on the grid: right, down, left, up. */
/** @type {ReadonlyArray<Point>} */
const WAYS = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/** @typedef {[number, number]} Point */
/** @typedef {Edge & { points: Point[] }} Routed */

/**
 * Where an edge leaves or enters `box`: the middle of a share of its
 * bottom or top edge, `share` of `shares`.
 * @param {Box} box
 * @param {'top' | 'bottom'} side
 * @param {number} share
 * @param {number} shares
 * @returns {Point}
 */
function port(box, side, share, shares) {
  const x = box.x + (box.w * (share + 1)) / (shares + 1);
  return [Math.round(x / CELL) * CELL, side === 'top' ? box.y : box.y + box.h];
}

/**
 * The sides an edge from `from` to `to` leaves and enters by.
 * @param {Box} from
 * @param {Box} to
 * @returns {['top' | 'bottom', 'top' | 'bottom']}
 */
function sides(from, to) {
  if (to.y > from.y) return ['bottom', 'top'];
  if (to.y < from.y) return ['top', 'bottom'];
  return ['bottom', 'bottom'];
}

/** A grid state and what reaching it cost. @typedef {{ cost: number, state: number }} Item */

/** A min-heap of grid states by cost. */
class Heap {
  /** @type {Item[]} */
  items = [];

  /**
   * Swap the items at `a` and `b` when the one at `b` costs less;
   * whether it did.
   * @param {number} a
   * @param {number} b
   * @returns {boolean}
   */
  lower(a, b) {
    const [first, second] = [this.items[a], this.items[b]];
    if (!first || !second || first.cost <= second.cost) return false;
    this.items[a] = second;
    this.items[b] = first;
    return true;
  }

  /** @param {number} cost @param {number} state */
  push(cost, state) {
    this.items.push({ cost, state });
    for (let at = this.items.length - 1; at > 0 && this.lower((at - 1) >> 1, at); at = (at - 1) >> 1);
  }

  /** @returns {Item | undefined} */
  pop() {
    const top = this.items[0];
    const last = this.items.pop();
    if (this.items.length === 0 || !last) return top;
    this.items[0] = last;
    for (let at = 0; ;) {
      const [left, right] = [2 * at + 1, 2 * at + 2];
      const less = (this.items[right]?.cost ?? Infinity) < (this.items[left]?.cost ?? Infinity) ? right : left;
      if (!this.lower(at, less)) return top;
      at = less;
    }
  }
}

/**
 * The grid of a board `width` by `height` around `boxes`: which cells a
 * tile, with a margin of a cell, takes.
 * @param {Box[]} boxes
 * @param {number} width
 * @param {number} height
 * @returns {{ columns: number, rows: number, blocked: Uint8Array }}
 */
function grid(boxes, width, height) {
  const columns = Math.ceil(width / CELL) + 3;
  const rows = Math.ceil(height / CELL) + 3;
  const blocked = new Uint8Array(columns * rows);
  for (const box of boxes) {
    const [left, top] = [Math.floor(box.x / CELL), Math.floor(box.y / CELL)];
    const [right, bottom] = [Math.ceil((box.x + box.w) / CELL), Math.ceil((box.y + box.h) / CELL)];
    for (let y = Math.max(0, top); y <= Math.min(rows - 1, bottom); y += 1) {
      for (let x = Math.max(0, left); x <= Math.min(columns - 1, right); x += 1) blocked[y * columns + x] = 1;
    }
  }
  return { columns, rows, blocked };
}

/**
 * The cheapest path of cells from `start` to `end`, each a cell outside
 * every tile; `taken` holds the cells earlier edges take. `null` when
 * the tiles close every way.
 * @param {{ columns: number, rows: number, blocked: Uint8Array }} board
 * @param {Point} start a cell
 * @param {Point} end a cell
 * @param {Uint8Array} taken
 * @returns {Point[] | null}
 */
function search(board, start, end, taken) {
  const { columns, rows, blocked } = board;
  const states = columns * rows * 4;
  const cost = new Float64Array(states).fill(Infinity);
  const from = new Int32Array(states).fill(-1);
  const heap = new Heap();
  const index = (/** @type {number} */ x, /** @type {number} */ y, /** @type {number} */ way) => ((y * columns + x) << 2) | way;
  for (let way = 0; way < 4; way += 1) {
    const at = index(start[0], start[1], way);
    cost[at] = 0;
    heap.push(0, at);
  }
  for (let next = heap.pop(); next; next = heap.pop()) {
    const { cost: paid, state } = next;
    if (paid > (cost[state] ?? Infinity)) continue;
    const cell = state >> 2;
    const [x, y, way] = [cell % columns, Math.floor(cell / columns), state & 3];
    if (x === end[0] && y === end[1]) return walkBack(from, state, columns);
    WAYS.forEach(([dx, dy], turn) => {
      const [nx, ny] = [x + dx, y + dy];
      if (nx < 0 || ny < 0 || nx >= columns || ny >= rows) return;
      const ncell = ny * columns + nx;
      const open = !blocked[ncell] || (nx === end[0] && ny === end[1]);
      if (!open) return;
      const crossed = taken[ncell] ?? 0;
      const step = paid + STEP + (turn === way ? 0 : BEND) + (crossed & axis(turn) ? ALONG : crossed ? SHARED : 0);
      const nstate = (ncell << 2) | turn;
      if (step < (cost[nstate] ?? Infinity)) {
        cost[nstate] = step;
        from[nstate] = state;
        heap.push(step, nstate);
      }
    });
  }
  return null;
}

/**
 * The bit of the line a step `way` runs on in a cell `taken` holds:
 * across or down.
 * @param {number} way
 * @returns {number}
 */
function axis(way) {
  return way % 2 === 0 ? 1 : 2;
}

/**
 * Mark in `taken` each cell of `path` with the lines it runs on there.
 * @param {Uint8Array} taken
 * @param {Point[]} path
 * @param {number} columns
 */
function take(taken, path, columns) {
  path.forEach(([x, y], at) => {
    for (const [ox, oy] of [path[at - 1], path[at + 1]].filter((other) => other !== undefined)) {
      const cell = y * columns + x;
      taken[cell] = (taken[cell] ?? 0) | (ox === x && oy !== y ? 2 : 1);
    }
  });
}

/**
 * The cells from the search's start to `state`, in order.
 * @param {Int32Array} from
 * @param {number} state
 * @param {number} columns
 * @returns {Point[]}
 */
function walkBack(from, state, columns) {
  /** @type {Point[]} */
  const cells = [];
  for (let at = state; at >= 0; at = from[at] ?? -1) {
    const cell = at >> 2;
    cells.push([cell % columns, Math.floor(cell / columns)]);
  }
  return cells.reverse();
}

/**
 * `points` with each point on a straight run between two others left
 * out: the corners, and the two ends.
 * @param {Point[]} points
 * @returns {Point[]}
 */
export function corners(points) {
  return points.filter((point, at) => {
    const before = points[at - 1];
    const after = points[at + 1];
    if (!before || !after) return true;
    const straight = (before[0] === point[0] && point[0] === after[0]) || (before[1] === point[1] && point[1] === after[1]);
    return !straight;
  });
}

/** An edge with the boxes of its ends. @typedef {Edge & { source: Box, sink: Box }} Boxed */

/**
 * The routes of `edges` among `boxes` on a board `width` by `height`:
 * each that sums names a rule forbids, then the other edges of `focus`,
 * the tile focused, none at rest. An edge with an end that has no box, a
 * pill's, and one the tiles close every way, are left out.
 * @param {Map<string, Box>} boxes
 * @param {Edge[]} edges
 * @param {string | null} focus
 * @param {{ width: number, height: number }} board
 * @returns {Routed[]}
 */
export function route(boxes, edges, focus, board) {
  const cells = grid([...boxes.values()], board.width, board.height);
  const taken = new Uint8Array(cells.columns * cells.rows);
  /** @type {Boxed[]} */
  const boxed = edges.flatMap((edge) => {
    const [source, sink] = [boxes.get(edge.from), boxes.get(edge.to)];
    return source && sink ? [{ ...edge, source, sink }] : [];
  });
  const forbidden = boxed.filter((edge) => edge.forbidden_names !== undefined);
  const other = boxed.filter((edge) => edge.forbidden_names === undefined);
  const out = other.filter((edge) => edge.from === focus);
  const into = other.filter((edge) => edge.to === focus);
  const ends = portsOf(forbidden, out, into);
  /** @type {Routed[]} */
  const routed = [];
  for (const edge of [...forbidden, ...out, ...into]) {
    const [leave, enter] = sides(edge.source, edge.sink);
    const [start, end] = ends.get(edge) ?? [port(edge.source, leave, 0, 1), port(edge.sink, enter, 0, 1)];
    const path = search(cells, beside(start, leave), beside(end, enter), taken);
    if (!path) continue;
    take(taken, path, cells.columns);
    /** @type {Point[]} */
    const inner = path.map(([x, y]) => [x * CELL, y * CELL]);
    const points = corners([start, ...inner, end]);
    const { from, to, forbidden_names: names } = edge;
    routed.push(names === undefined ? { from, to, points } : { from, to, forbidden_names: names, points });
  }
  return routed;
}

/**
 * The port each edge leaves and enters by. The edges of `forbidden` and
 * `out` that leave one side of a tile spread across it in the order of
 * their sinks; those of `forbidden` that enter one side spread in the
 * order of their sources, and the edges of `into` share one port after
 * them.
 * @param {Boxed[]} forbidden
 * @param {Boxed[]} out
 * @param {Boxed[]} into
 * @returns {Map<Boxed, [Point, Point]>}
 */
function portsOf(forbidden, out, into) {
  /** @param {Box} box @returns {[number, number]} */
  const across = (box) => [box.x, box.y];
  const leaving = shares([...forbidden, ...out], (edge) => `${edge.from} ${sides(edge.source, edge.sink)[0]}`, (edge) => across(edge.sink));
  const entering = shares([...forbidden, ...into], (edge) => `${edge.to} ${sides(edge.source, edge.sink)[1]}`,
    (edge) => (into.includes(edge) ? [Infinity, 0] : across(edge.source)));
  /** @type {Map<Boxed, [Point, Point]>} */
  const ends = new Map();
  for (const edge of [...forbidden, ...out, ...into]) {
    const [leave, enter] = sides(edge.source, edge.sink);
    const [out, outOf] = leaving.get(edge) ?? [0, 1];
    const [into, intoOf] = entering.get(edge) ?? [0, 1];
    ends.set(edge, [port(edge.source, leave, out, outOf), port(edge.sink, enter, into, intoOf)]);
  }
  return ends;
}

/**
 * The share of a side each of `edges` takes, and how many it is cut in:
 * the edges `side` puts on one side in the order `place` gives, those
 * placed alike sharing one.
 * @param {Boxed[]} edges
 * @param {(edge: Boxed) => string} side
 * @param {(edge: Boxed) => [number, number]} place
 * @returns {Map<Boxed, [number, number]>}
 */
function shares(edges, side, place) {
  /** @type {Map<string, Boxed[]>} */
  const bySide = new Map();
  for (const edge of edges) {
    const group = bySide.get(side(edge));
    if (group) group.push(edge);
    else bySide.set(side(edge), [edge]);
  }
  /** @param {[number, number]} a @param {[number, number]} b */
  const compare = (a, b) => a[0] - b[0] || a[1] - b[1];
  /** @type {Map<Boxed, [number, number]>} */
  const shared = new Map();
  for (const group of bySide.values()) {
    const sorted = [...group].sort((a, b) => compare(place(a), place(b)));
    let at = 0;
    const placed = sorted.map((edge, n) => {
      const before = sorted[n - 1];
      if (before && compare(place(before), place(edge)) !== 0) at += 1;
      return at;
    });
    sorted.forEach((edge, n) => shared.set(edge, [placed[n] ?? 0, at + 1]));
  }
  return shared;
}

/**
 * The cell just outside a tile's `side` at the port `point`.
 * @param {Point} point
 * @param {'top' | 'bottom'} side
 * @returns {Point}
 */
function beside(point, side) {
  return [Math.round(point[0] / CELL), Math.round(point[1] / CELL) + (side === 'top' ? -1 : 1)];
}

/**
 * The SVG path of `points`, each corner rounded at `RADIUS` or half the
 * shorter run beside it.
 * @param {Point[]} points
 * @returns {string}
 */
export function pathData(points) {
  const first = points[0];
  if (!first) return '';
  let d = `M${first[0]},${first[1]}`;
  for (let at = 1; at < points.length; at += 1) {
    const [before, point, after] = [points[at - 1], points[at], points[at + 1]];
    if (!before || !point) continue;
    if (!after) {
      d += ` L${point[0]},${point[1]}`;
      continue;
    }
    const r = Math.min(RADIUS, length(before, point) / 2, length(point, after) / 2);
    const [ix, iy] = toward(point, before, r);
    const [ox, oy] = toward(point, after, r);
    d += ` L${ix},${iy} Q${point[0]},${point[1]} ${ox},${oy}`;
  }
  return d;
}

/** @param {Point} a @param {Point} b @returns {number} */
function length(a, b) {
  return Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]);
}

/**
 * The point `r` from `from` toward `to`, on their run.
 * @param {Point} from
 * @param {Point} to
 * @param {number} r
 * @returns {Point}
 */
function toward(from, to, r) {
  return [from[0] + Math.sign(to[0] - from[0]) * r, from[1] + Math.sign(to[1] - from[1]) * r];
}

/**
 * Where the count of each of `routes` is written: the point on its path,
 * a cell at a time, nearest the point halfway along it that is
 * `LABEL_ACROSS` or `LABEL_DOWN` clear of every count written before;
 * that halfway point where none is; `null` for a path with no point.
 * @param {Routed[]} routes
 * @returns {Array<Point | null>}
 */
export function labels(routes) {
  /** @type {Point[]} */
  const written = [];
  return routes.map((edge) => {
    const along = stations(edge.points);
    const clear = along.find(([x, y]) => written.every(([wx, wy]) => Math.abs(x - wx) >= LABEL_ACROSS || Math.abs(y - wy) >= LABEL_DOWN));
    const at = clear ?? along[0] ?? null;
    if (at) written.push(at);
    return at;
  });
}

/**
 * The points a cell apart along `points`, the nearest to its halfway
 * point first.
 * @param {Point[]} points
 * @returns {Point[]}
 */
function stations(points) {
  /** @type {Array<[Point, number]>} */
  const along = [];
  let walked = 0;
  for (let at = 1; at < points.length; at += 1) {
    const [a, b] = [points[at - 1], points[at]];
    if (!a || !b) continue;
    const run = length(a, b);
    for (let step = 0; step < run; step += CELL) along.push([toward(a, b, step), walked + step]);
    walked += run;
  }
  const last = points[points.length - 1];
  if (last) along.push([last, walked]);
  return along.sort(([, a], [, b]) => Math.abs(a - walked / 2) - Math.abs(b - walked / 2)).map(([point]) => point);
}

/**
 * The SVG path of the arrowhead at the end of `points`, pointing along
 * its last run; empty for a path of one point.
 * @param {Point[]} points
 * @returns {string}
 */
export function arrowData(points) {
  const end = points[points.length - 1];
  const before = points[points.length - 2];
  if (!end || !before) return '';
  const down = end[1] >= before[1] ? 1 : -1;
  const [x, y] = end;
  return `M${x - 4},${y - 6 * down} L${x},${y} L${x + 4},${y - 6 * down} Z`;
}
