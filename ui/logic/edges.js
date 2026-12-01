// The routes of the edges a map draws: the focused tile's alone, never a
// whole level's. Each edge is a shortest path on a grid of `CELL` pixels
// around the tiles, a margin kept, a bend and a cell another edge already
// takes each costing more than a step. An edge leaves the bottom of a
// tile and enters the top of a tile below it (the top of one above it
// and the bottom of one beside it the other way about); the focused
// tile's edges in share one port, its edges out leave from ports in the
// order of their ends across the level. The drawing is orthogonal, each
// corner rounded at `RADIUS`, its end an arrowhead.

/** @import { Box } from './layout.js' */

/** The grid's pitch, in pixels. */
export const CELL = 10;

/** A corner's radius, in pixels. */
const RADIUS = 6;

/** What a step, a bend and a cell an earlier edge takes cost. */
const STEP = 1;
const BEND = 4;
const SHARED = 3;

/** The four ways a path goes on the grid: right, down, left, up. */
/** @type {ReadonlyArray<Point>} */
const WAYS = [[1, 0], [0, 1], [-1, 0], [0, -1]];

/** @typedef {[number, number]} Point */
/** @typedef {{ from: string, to: string, points: Point[] }} Routed */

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
      const step = paid + STEP + (turn === way ? 0 : BEND) + (taken[ncell] ? SHARED : 0);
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

/**
 * The routes of `edges` among `boxes` on a board `width` by `height`.
 * `focus` is the tile whose edges they are: its edges out leave from
 * ports ordered by their ends' places, its edges in share one port. An
 * edge with an end that has no box, a pill's, and one the tiles close
 * every way, are left out.
 * @param {Map<string, Box>} boxes
 * @param {Array<{ from: string, to: string }>} edges
 * @param {string} focus
 * @param {{ width: number, height: number }} board
 * @returns {Routed[]}
 */
export function route(boxes, edges, focus, board) {
  const cells = grid([...boxes.values()], board.width, board.height);
  const taken = new Uint8Array(cells.columns * cells.rows);
  /** @type {Array<{ from: string, to: string, source: Box, sink: Box }>} */
  const boxed = edges.flatMap((edge) => {
    const [source, sink] = [boxes.get(edge.from), boxes.get(edge.to)];
    return source && sink ? [{ ...edge, source, sink }] : [];
  });
  const out = boxed.filter((edge) => edge.from === focus).sort((a, b) => a.sink.x - b.sink.x);
  const into = boxed.filter((edge) => edge.to === focus);
  /** @type {Routed[]} */
  const routed = [];
  for (const edge of [...out, ...into]) {
    const [leave, enter] = sides(edge.source, edge.sink);
    const outward = edge.from === focus;
    const shares = outward ? out.filter((other) => sides(edge.source, other.sink)[0] === leave) : [];
    const start = port(edge.source, leave, outward ? shares.indexOf(edge) : 0, outward ? shares.length : 1);
    const end = port(edge.sink, enter, 0, 1);
    const path = search(cells, beside(start, leave), beside(end, enter), taken);
    if (!path) continue;
    for (const [x, y] of path) taken[y * cells.columns + x] = 1;
    /** @type {Point[]} */
    const inner = path.map(([x, y]) => [x * CELL, y * CELL]);
    routed.push({ from: edge.from, to: edge.to, points: corners([start, ...inner, end]) });
  }
  return routed;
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
