// The layout of a level of the map: the edges the command gives among the
// level's children, its tiles in rows by them, users above what they use,
// and each tile's place on the board. Layout alone: no count or state is
// made here, and an edge is one the command gives between two children.
//
// A row is a tile's height above what nothing it uses: 0 for a tile that
// uses no other, else one more than the highest it uses, an edge that
// closes a cycle set aside. A tile that something uses and that uses
// nothing it must sit above moves down to the row under its lowest user,
// so its edges are short. A row wider than the board is split into rows
// in turn. In each row tiles go by the mean place of their neighbours in
// the rows above, then below, a few sweeps, which crosses fewer edges.

/** @import { Child } from './names.js' */

/** @typedef {Omit<Child['edges']['siblings'][number], 'to'>} Weights */

/** An edge between two tiles, with the names a rule forbids that it sums where the command gives them. @typedef {{ from: string, to: string, forbidden_names?: number }} Edge */
/** @typedef {{ x: number, y: number, w: number, h: number }} Box */

/** The sweeps that order the rows. */
const SWEEPS = 4;

/**
 * Each of `ids`, in the level's order, with what it uses and what uses
 * it among them; an edge to itself or outside them is left out.
 * @param {string[]} ids
 * @param {Edge[]} edges
 * @returns {{ uses: Map<string, string[]>, users: Map<string, string[]> }}
 */
function neighbours(ids, edges) {
  /** @type {Map<string, string[]>} */
  const uses = new Map(ids.map((id) => [id, []]));
  /** @type {Map<string, string[]>} */
  const users = new Map(ids.map((id) => [id, []]));
  for (const { from, to } of edges) {
    const out = uses.get(from);
    const into = users.get(to);
    if (from === to || !out || !into || out.includes(to)) continue;
    out.push(to);
    into.push(from);
  }
  return { uses, users };
}

/**
 * The edges of `uses` with those that close a cycle left out: a walk in
 * the level's order drops each edge into a tile the walk is still in.
 * @param {string[]} ids
 * @param {Map<string, string[]>} uses
 * @returns {Map<string, string[]>}
 */
function acyclic(ids, uses) {
  /** @type {Map<string, string[]>} */
  const kept = new Map(ids.map((id) => [id, []]));
  /** @type {Map<string, 'open' | 'done'>} */
  const seen = new Map();
  /** @param {string} id */
  const visit = (id) => {
    seen.set(id, 'open');
    for (const to of uses.get(id) ?? []) {
      if (seen.get(to) === 'open') continue;
      kept.get(id)?.push(to);
      if (!seen.has(to)) visit(to);
    }
    seen.set(id, 'done');
  };
  for (const id of ids) if (!seen.has(id)) visit(id);
  return kept;
}

/**
 * Each tile's height: how many rows it sits above the lowest.
 * @param {string[]} ids
 * @param {Edge[]} edges
 * @returns {Map<string, number>}
 */
export function heights(ids, edges) {
  const { uses, users } = neighbours(ids, edges);
  const kept = acyclic(ids, uses);
  /** @type {Map<string, number>} */
  const height = new Map();
  /** @param {string} id @returns {number} */
  const of = (id) => {
    const known = height.get(id);
    if (known !== undefined) return known;
    const below = (kept.get(id) ?? []).map(of);
    const own = below.length === 0 ? 0 : 1 + Math.max(...below);
    height.set(id, own);
    return own;
  };
  ids.forEach(of);
  const byHeight = [...ids].sort((a, b) => (height.get(b) ?? 0) - (height.get(a) ?? 0));
  for (const id of byHeight) {
    const over = (users.get(id) ?? []).filter((user) => kept.get(user)?.includes(id));
    if (over.length === 0 || (kept.get(id) ?? []).length > 0) continue;
    height.set(id, Math.min(...over.map((user) => height.get(user) ?? 1)) - 1);
  }
  return height;
}

/**
 * The rows of `ids`, top first, each at most `perRow` tiles.
 * @param {string[]} ids in the level's order
 * @param {Edge[]} edges
 * @param {number} perRow
 * @returns {string[][]}
 */
export function rows(ids, edges, perRow) {
  const height = heights(ids, edges);
  const top = Math.max(0, ...height.values());
  /** @type {string[][]} */
  const byHeight = Array.from({ length: top + 1 }, () => []);
  for (const id of ids) byHeight[top - (height.get(id) ?? 0)]?.push(id);
  /** @type {string[][]} */
  const split = [];
  for (const row of byHeight) {
    for (let at = 0; at < row.length; at += Math.max(1, perRow)) split.push(row.slice(at, at + Math.max(1, perRow)));
  }
  return ordered(split, neighbours(ids, edges));
}

/**
 * `layered` with each row ordered by the mean place of each tile's
 * neighbours in the rows already ordered, down then up.
 * @param {string[][]} layered
 * @param {{ uses: Map<string, string[]>, users: Map<string, string[]> }} links
 * @returns {string[][]}
 */
function ordered(layered, links) {
  const result = layered.map((row) => [...row]);
  /** @type {Map<string, number>} */
  const place = new Map();
  const mark = () => result.forEach((row) => row.forEach((id, at) => place.set(id, (at + 0.5) / row.length)));
  mark();
  for (let sweep = 0; sweep < SWEEPS; sweep += 1) {
    const down = sweep % 2 === 0;
    const order = down ? result.map((_, at) => at) : result.map((_, at) => result.length - 1 - at);
    for (const at of order) {
      const row = result[at];
      if (!row) continue;
      /** @param {string} id */
      const mean = (id) => {
        const near = [...(links.uses.get(id) ?? []), ...(links.users.get(id) ?? [])];
        const placed = near.map((other) => place.get(other)).filter((x) => x !== undefined);
        return placed.length === 0 ? (place.get(id) ?? 0) : placed.reduce((a, b) => a + b, 0) / placed.length;
      };
      const keyed = row.map((id) => ({ id, key: mean(id) }));
      keyed.sort((a, b) => a.key - b.key);
      result[at] = keyed.map(({ id }) => id);
      mark();
    }
  }
  return result;
}

/**
 * The geometry of the board: a tile's size, the gaps between tiles and
 * rows, and the pitch every place snaps to.
 * @typedef {{ tileWidth: number, tileHeight: number, columnGap: number, rowGap: number, pitch: number }} Geometry
 */

/**
 * Each tile's box on the board, each row centred, and the board's size.
 * @param {string[][]} layered
 * @param {Geometry} geometry
 * @returns {{ boxes: Map<string, Box>, width: number, height: number }}
 */
export function place(layered, geometry) {
  const { tileWidth, tileHeight, columnGap, rowGap, pitch } = geometry;
  const widthOf = (/** @type {number} */ count) => count * tileWidth + Math.max(0, count - 1) * columnGap;
  const width = Math.max(0, ...layered.map((row) => widthOf(row.length)));
  /** @type {Map<string, Box>} */
  const boxes = new Map();
  layered.forEach((row, at) => {
    const left = Math.round((width - widthOf(row.length)) / 2 / pitch) * pitch;
    row.forEach((id, column) => {
      boxes.set(id, { x: left + column * (tileWidth + columnGap), y: at * (tileHeight + rowGap), w: tileWidth, h: tileHeight });
    });
  });
  const height = layered.length * tileHeight + Math.max(0, layered.length - 1) * rowGap;
  return { boxes, width, height };
}

/**
 * The edges among `children` the command gives: each edge to a sibling
 * that carries a dependency ([`carries`]).
 * @param {Child[]} children
 * @returns {Edge[]}
 */
export function edgesOf(children) {
  return children.flatMap((child) => child.edges.siblings
    .filter(carries)
    .map((edge) => (edge.forbidden_names === undefined
      ? { from: child.address, to: edge.to }
      : { from: child.address, to: edge.to, forbidden_names: edge.forbidden_names })));
}

/**
 * Whether the links `weights` sums carry a dependency, so the map draws
 * them between two tiles or names them outside a level. One does: an
 * import that is one, a crate's dependency, a target's use of its
 * library, or a name a rule forbids, whatever it resolves to; links of
 * re-exports alone carry none.
 * @param {Weights} weights
 * @returns {boolean}
 */
export function carries(weights) {
  return (weights.imports !== undefined && weights.imports.count > 0) || weights.dependencies !== undefined
    || weights.targets !== undefined || weights.forbidden_names !== undefined;
}

/**
 * How many tiles of `geometry` a row of a board `width` pixels wide
 * holds: one at least.
 * @param {number} width
 * @param {{ tileWidth: number, columnGap: number }} geometry
 * @returns {number}
 */
export function columns(width, geometry) {
  return Math.max(1, Math.floor((width + geometry.columnGap) / (geometry.tileWidth + geometry.columnGap)));
}
