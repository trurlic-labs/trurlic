// System: a level of the code tree, the code tree beside it. The map
// shows the level's children as tiles in rows, users above what they use,
// each marked by what it is beside its path and by `undecided` where a
// rule leaves it so. At rest it draws only the edges that sum names a
// rule forbids, each with its count. Focus on a tile draws its edges too
// and reads out the forbidden names the command gives it and the
// decisions they break, or its doc, then what it uses and what uses it,
// in the level and outside it. Past `MAX_TILES` children, only a child at
// an end of a forbidden name, or where a decision is broken or does not
// resolve, a proposal asks first or a revision waits, is a tile; the rest
// are pills. A level with no edge, and the Decisions view, list the decisions
// at and under the node, grouped by the child they lie in, each with what
// holds it.

/** @import { MapResult, MapDecisionsResult } from './types/routes.js' */
/** @import { View, Key, Where } from './shell.js' */
/** @import { Box, Edge } from './logic/layout.js' */
/** @import { Routed } from './logic/edges.js' */
/** @import { Child } from './logic/names.js' */
/** @import { Stop } from './logic/query.js' */
/** @import { Touch } from './change.js' */

import { touchedFiles } from './change.js';
import { h, kbd, svg } from './dom.js';
import { COUNTED, countChip, glyph, heldBy } from './glyph.js';
import { arrowData, labels, pathData, route as routed } from './logic/edges.js';
import { carries, columns, edgesOf, place, rows } from './logic/layout.js';
import { chainOf, nameOf } from './logic/address.js';
import { enterable, marks, visible, written } from './logic/names.js';
import { childHref, href, upFrom } from './logic/route.js';
import { signalOf, stateOf, waiting } from './logic/state.js';
import { afterPosition, readAll, readLevel, readLevels } from './pages.js';
import { cuts, stopped } from './shell.js';
import { standing, tree } from './tree.js';

/** The children a map shows all as tiles. */
const MAX_TILES = 12;

/** The rows of a group of the Decisions view before it sends on to its child. */
const GROUP_ROWS = 5;

/** The board's geometry, in pixels. */
const GEOMETRY = { tileWidth: 240, tileHeight: 36, columnGap: 40, rowGap: 34, pitch: 20 };

/**
 * The System place: the map, or with `route.place` `decisions` the
 * Decisions view, of the node `route.node` names, the top for none.
 * @param {{ place: 'system' | 'decisions', node: string | null }} route
 * @returns {Promise<View>}
 */
export async function system(route) {
  const { node } = route;
  const [own, change] = await Promise.all([readLevel(node), touchedFiles()]);
  const chain = own.kind === 'result' && node !== null ? chainOf(node) : [];
  const levels = await readLevels(chain);
  const where = standing(chain, levels);
  const above = chain.length === 0 ? href({ place: 'review' }) : upFrom(chain, levels);
  const up = above === null ? {} : { up: above };
  if (own.kind !== 'result') return { where, node: frame(chain, levels, change, stopped(own)), keys: [], ...up };
  const { children } = own;
  const edges = edgesOf(children);
  const drawn = edges.length > 0 && route.place === 'system';
  const name = node === null ? 'System' : visible(nameOf(node));
  const readout = drawn ? h('div', { class: 'mread', 'aria-live': 'polite' }, h('p'), h('p')) : null;
  const drawing = readout ? map(children, edges, readout) : null;
  const body = drawing ? drawing.node : await decisions(node, children);
  /** @type {Key[]} */
  const keys = edges.length > 0 ? [['m', 'map'], ['d', 'decisions'], ['esc', 'up']] : [['esc', 'up']];
  return {
    where,
    node: frame(chain, levels, change, head(node, name, own.results, edges.length > 0, drawn), body, readout),
    keys,
    ...up,
    ...(drawing ? { mounted: drawing.mounted } : {}),
    onKey: (key) => {
      if (edges.length === 0 || (key !== 'm' && key !== 'd')) return false;
      location.hash = href({ place: key === 'm' ? 'system' : 'decisions', node });
      return true;
    },
  };
}

/**
 * The place's element: the tree, and the page beside it.
 * @param {string[]} chain
 * @param {Array<Child[] | Stop>} levels
 * @param {Map<string, Touch> | Stop} change the files the change touched
 * @param {...(Node | null)} page
 * @returns {HTMLElement}
 */
function frame(chain, levels, change, ...page) {
  return h('div', { class: 'sysw' }, tree(chain, levels, change),
    h('div', { class: 'scroll mscroll', 'data-scroll': true }, h('div', { class: 'mpage' }, page)));
}

/**
 * The head: the node's name and marks, what waits in it, the switch
 * between its map and its decisions where it has a map, and what the
 * command cut.
 * @param {string | null} node
 * @param {string} name
 * @param {[MapResult, ...MapResult[]]} pages
 * @param {boolean} mapped
 * @param {boolean} drawn
 * @returns {HTMLElement}
 */
function head(node, name, pages, mapped, drawn) {
  const counts = pages[0].decisions;
  const chips = waiting(counts).filter(([, count]) => count > 0)
    .map(([state, count]) => h('span', { class: `${state === 'prop' ? 'wpl' : 'spill'} ${state}` }, h('b', {}, String(count)), ` ${COUNTED[state]}`));
  /**
   * @param {boolean} on
   * @param {'system' | 'decisions'} place
   * @param {string} label
   * @param {string} key
   * @param {string | null} count
   */
  const choice = (on, place, label, key, count) => h('a', {
    class: on ? 'on' : '', href: href({ place, node }), 'aria-current': on ? 'page' : false,
  }, label, count === null ? null : h('span', { class: 'ct' }, count), kbd(key));
  return h('div', { class: 'mhead' },
    h('div', { class: 'mh1' },
      h('h1', {}, h('b', {}, name)),
      h('span', { class: 'mmk' }, marks(pages[0].holder).join(' \u00b7 ')),
      h('span', { class: 'mwait' }, chips),
      mapped ? h('nav', { class: 'mswitch', 'aria-label': 'Map or decisions' },
        choice(drawn, 'system', 'Map', 'm', null),
        choice(!drawn, 'decisions', 'Decisions', 'd', String(counts.total))) : null),
    cuts(pages));
}

/**
 * A tile or a pill of `child`, a door into it, marked `undecided` where a
 * rule leaves it so, `light` on its focus and hover and `dim` when they
 * leave.
 * @param {Child} child
 * @param {boolean} pill
 * @param {() => void} light
 * @param {() => void} dim
 * @returns {HTMLAnchorElement}
 */
function tile(child, pill, light, dim) {
  const signal = signalOf(child.decisions);
  const bare = child.decisions.total === 0;
  return h('a', {
    class: `ctile${pill ? ' p' : ''}${bare ? ' none' : ''}${child.kind === 'missing' ? ' missing' : ''}${signal ? ` ${signal.state}` : ''}`,
    href: childHref(child),
    on: { focus: light, mouseenter: light, blur: dim, mouseleave: dim },
  },
  h('span', { class: 'mtn' }, written(child)),
  h('span', { class: 'mmk' }, marks(child).join(' \u00b7 ')),
  h('span', { class: 'mw' },
    signal && signal.state !== 'prop' ? countChip(signal.state, signal.count) : null,
    bare ? null : h('span', { class: 'wt', title: `${child.decisions.total} decisions` }, String(child.decisions.total))),
  child.undecided ? h('span', { class: 'und' }, 'undecided') : null,
  enterable(child)
    ? h('span', { class: 'go' }, svg('svg', { class: 'tw', 'aria-hidden': 'true', width: 12, height: 12, viewBox: '0 0 16 16' },
      svg('path', { d: 'M6 3l5 5-5 5', fill: 'none', stroke: 'currentColor', 'stroke-width': 2 })))
    : null);
}

/**
 * The map of `children`: the tiles, the pills under them and the drawing
 * of a focused tile's edges, which `readout` reads out; the tiles placed
 * in rows as wide as the board, once it is mounted and its width known,
 * and again on each resize that changes that width.
 * @param {Child[]} children
 * @param {Edge[]} edges
 * @param {HTMLElement} readout
 * @returns {{ node: HTMLElement, mounted: () => void }}
 */
function map(children, edges, readout) {
  const loud = children.length <= MAX_TILES
    ? children
    : children.filter((child) => child.forbidden !== undefined || child.decisions.broken > 0 || child.decisions.decisions_not_resolving > 0
      || child.decisions.asks_first > 0 || child.decisions.revised > 0);
  const tiled = new Set(loud.map((child) => child.address));
  const drawing = svg('svg', { 'aria-hidden': 'true' });
  const surface = h('div', { class: 'map' }, drawing);
  /** @type {Map<string, HTMLAnchorElement>} */
  const tiles = new Map();
  const byAddress = new Map(children.map((child) => [child.address, child]));
  /** The board as its rows place the tiles. @type {{ boxes: Map<string, Box>, width: number, height: number }} */
  let board = { boxes: new Map(), width: 0, height: 0 };
  /** @param {Child} child */
  const light = (child) => () => focus({ surface, drawing, tiles, readout }, board, edges, byAddress, child);
  const dim = () => rest({ surface, drawing, tiles, readout }, board, edges);
  for (const child of children) tiles.set(child.address, tile(child, !tiled.has(child.address), light(child), dim));
  const pills = children.filter((child) => !tiled.has(child.address)).map((child) => tiles.get(child.address));
  const box = h('div', { class: 'mbox' }, surface, pills.length > 0 ? h('div', { class: 'pills' }, pills) : null);
  /** The board's width the tiles were last placed in. */
  let placedIn = -1;
  const lay = () => {
    const style = getComputedStyle(box);
    const width = box.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    if (width === placedIn) return;
    placedIn = width;
    board = place(rows([...tiled], edges, columns(width, GEOMETRY)), GEOMETRY);
    drawing.setAttribute('width', String(board.width));
    drawing.setAttribute('height', String(board.height));
    for (const child of loud) {
      const at = board.boxes.get(child.address);
      const element = tiles.get(child.address);
      if (!at || !element) continue;
      element.style.left = `${at.x}px`;
      element.style.top = `${at.y}px`;
      element.style.width = `${at.w}px`;
      element.style.height = `${at.h}px`;
      surface.append(element);
    }
    surface.style.width = `${board.width}px`;
    surface.style.height = `${board.height}px`;
    dim();
  };
  // A resize lays the map out again while it is shown; the first after it
  // is gone takes the listener away.
  const resized = () => {
    if (box.isConnected) lay();
    else removeEventListener('resize', resized);
  };
  const mounted = () => {
    lay();
    addEventListener('resize', resized);
  };
  return { node: box, mounted };
}

/**
 * The elements a focus on the map writes: the map's surface and drawing,
 * each tile and pill by address, and the readout.
 * @typedef {{ surface: HTMLElement, drawing: SVGSVGElement, tiles: Map<string, HTMLAnchorElement>, readout: HTMLElement }} Board
 */

/**
 * Draw `routes`, an edge of `focused` as leaving or entering it, an edge
 * that sums names a rule forbids as forbidden, with its count where
 * `labels` writes it when it is more than one.
 * @param {SVGSVGElement} drawing
 * @param {Routed[]} routes
 * @param {string | null} focused
 */
function draw(drawing, routes, focused) {
  const counted = routes.filter((edge) => (edge.forbidden_names ?? 0) > 1);
  const written = labels(counted);
  const lines = routes.map((edge) => {
    const tone = edge.forbidden_names !== undefined ? 'bad' : edge.from === focused ? 'out' : 'in';
    return svg('g', { class: `me ${tone}` },
      svg('path', { class: 'ln', d: pathData(edge.points) }),
      svg('path', { class: 'ah', d: arrowData(edge.points) }));
  });
  const counts = counted.flatMap((edge, at) => {
    const point = written[at];
    return point ? [svg('g', { class: 'me bad' }, svg('text', { class: 'mc', x: point[0], y: point[1] }, String(edge.forbidden_names)))] : [];
  });
  drawing.replaceChildren(...lines, ...counts);
}

/**
 * Draw the edges of the tile of `child`, beside every forbidden one, and
 * read it out: its forbidden names and the decisions they break, in place
 * of its doc. Then what it uses and what uses it, by every edge of the
 * level, those to a pill among them, to which no edge is drawn; the files
 * whose imports the index does not read, where there are any, in place of
 * a use of nothing; and the nodes outside the level its links run to and
 * from, to which no edge is drawn either.
 * @param {Board} drawn
 * @param {{ boxes: Map<string, Box>, width: number, height: number }} board
 * @param {Edge[]} edges
 * @param {Map<string, Child>} byAddress
 * @param {Child} child
 */
function focus(drawn, board, edges, byAddress, child) {
  const { address } = child;
  const own = edges.filter((edge) => edge.from === address || edge.to === address);
  const drawnEdges = edges.filter((edge) => edge.forbidden_names !== undefined || own.includes(edge));
  draw(drawn.drawing, routed(board.boxes, drawnEdges, address, board), address);
  drawn.surface.classList.add('focus');
  const near = new Set(own.flatMap((edge) => [edge.from, edge.to]));
  for (const [at, element] of drawn.tiles) {
    element.classList.toggle('lit', at === address);
    element.classList.toggle('near', at !== address && near.has(at));
  }
  /** @param {string} other */
  const labelOf = (other) => {
    const known = byAddress.get(other);
    return known ? written(known) : visible(other);
  };
  const uses = own.filter((edge) => edge.from === address).map((edge) => labelOf(edge.to));
  const users = own.filter((edge) => edge.to === address).map((edge) => labelOf(edge.from));
  const { outside } = child.edges;
  const usesOutside = outside.filter((edge) => edge.uses !== undefined && carries(edge.uses)).map((edge) => visible(edge.node));
  const usedOutside = outside.filter((edge) => edge.used_by !== undefined && carries(edge.used_by)).map((edge) => visible(edge.node));
  const { doc, forbidden, imports } = child;
  const unread = imports === undefined || imports.unread_files === 0 ? null
    : `imports of ${imports.unread_files === 1 ? '1 file' : `${imports.unread_files} files`} not read`;
  drawn.readout.replaceChildren(
    h('p', {}, h('span', { class: 'nm' }, written(child)),
      forbidden ? breaking(forbidden) : doc ? h('span', { class: 'dc' }, doc.text) : null),
    h('p', { class: 'us' },
      uses.length > 0 ? ['uses ', h('b', {}, uses.join(', '))] : unread ?? 'uses nothing here',
      uses.length > 0 && unread !== null ? [h('i', {}, '\u00b7'), unread] : null,
      h('i', {}, '\u00b7'),
      users.length > 0 ? ['used by ', h('b', {}, users.join(', '))] : 'used by nothing here',
      usesOutside.length > 0 ? [h('i', {}, '\u00b7'), 'outside, uses ', h('b', {}, usesOutside.join(', '))] : null,
      usedOutside.length > 0 ? [h('i', {}, '\u00b7'), 'outside, used by ', h('b', {}, usedOutside.join(', '))] : null));
}

/**
 * What a tile at an end of a forbidden name reads out, as the command
 * gives it: the names that break a rule its files write, those that point
 * to it, each where there is one, then the decisions broken and how many
 * more the command left out.
 * @param {NonNullable<Child['forbidden']>} forbidden
 * @returns {HTMLElement}
 */
function breaking(forbidden) {
  const { names, named, decisions, omitted } = forbidden;
  /** @param {number} count */
  const breakers = (count) => (count === 1 ? '1 name that breaks a rule' : `${count} names that break a rule`);
  const counts = [
    names > 0 ? `writes ${breakers(names)}` : null,
    named > 0 ? `${breakers(named)} ${named === 1 ? 'points' : 'point'} to it` : null,
  ].filter((part) => part !== null);
  return h('span', { class: 'dc bad' }, h('b', {}, counts.join(' \u00b7 ')),
    ` \u00b7 broken: ${decisions.map(visible).join(', ')}${omitted ? ` and ${omitted} more` : ''}`);
}

/**
 * The map at rest: no edge drawn but those that sum names a rule
 * forbids, nothing lit, nothing read out.
 * @param {Board} drawn
 * @param {{ boxes: Map<string, Box>, width: number, height: number }} board
 * @param {Edge[]} edges
 */
function rest(drawn, board, edges) {
  draw(drawn.drawing, routed(board.boxes, edges.filter((edge) => edge.forbidden_names !== undefined), null, board), null);
  drawn.surface.classList.remove('focus');
  for (const element of drawn.tiles.values()) element.classList.remove('lit', 'near');
  drawn.readout.replaceChildren(h('p'), h('p'));
}

/**
 * The Decisions view: the decisions at and under the node `node`, those
 * anchored on the node itself first, then each child's in the level's
 * order, the first `GROUP_ROWS` of a child's and a door to the rest.
 * @param {string | null} node
 * @param {Child[]} children
 * @returns {Promise<HTMLElement>}
 */
async function decisions(node, children) {
  const read = await readAll('/api/map/decisions', node === null ? {} : { node }, afterPosition);
  if (read.kind !== 'result') return stopped(read);
  const listed = read.results.flatMap((page) => page.decisions);
  const here = listed.filter((decision) => decision.children.length === 0);
  const groups = children.map((child) => {
    const own = listed.filter((decision) => decision.children.includes(child.address));
    if (own.length === 0) return null;
    const rest = own.length > GROUP_ROWS
      ? h('a', { class: 'more', href: enterable(child) ? href({ place: 'decisions', node: child.address }) : childHref(child) }, `the rest in ${written(child)}`)
      : null;
    return group(h('a', { class: 'dgo', href: childHref(child) }, written(child)), own.slice(0, GROUP_ROWS), rest);
  });
  const label = node === null ? 'anchored nowhere' : 'anchored on this node itself';
  const atNode = here.length > 0 ? group(h('span', { class: 'dgo own' }, label), here, null) : null;
  return h('div', { class: 'lvdec' }, cuts(read.results), atNode, groups);
}

/**
 * A group of the Decisions view under its head.
 * @param {HTMLElement} label
 * @param {MapDecisionsResult['decisions']} listed
 * @param {HTMLElement | null} rest
 * @returns {HTMLElement}
 */
function group(label, listed, rest) {
  return h('section', { class: 'dgrp' }, h('h2', { class: 'dgh' }, label),
    h('div', { class: 'rows' }, listed.map((decision) => h('a', { class: 'ql', href: href({ place: 'decision', name: decision.decision }) },
      glyph(stateOf(decision)),
      h('span', { class: 'tx' }, h('span', { class: 'ch' }, decision.choice)),
      h('span', { class: 'meta' }, heldBy(decision.held_by), h('span', { class: 'cp mono' }, visible(decision.decision)))))),
    rest);
}
