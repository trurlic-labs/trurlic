// System: a level of the code tree, the code tree beside it. The map
// shows the level's children as tiles in rows, users above what they use,
// and draws no edge at rest; focus on a tile draws its edges and reads out
// its doc and what it uses and what uses it. Past `MAX_TILES` children,
// only a child where a decision does not resolve, a proposal asks first or
// a revision waits is a tile, the rest are pills. A level with no edge,
// and the Decisions view, list the decisions at and under the node,
// grouped by the child they lie in.

/** @import { MapResult, MapDecisionsResult } from './types/routes.js' */
/** @import { View, Key, Where } from './shell.js' */
/** @import { Box, Edge } from './logic/layout.js' */
/** @import { Child } from './logic/names.js' */
/** @import { Stop } from './api.js' */

import { h, kbd, svg } from './dom.js';
import { COUNTED, countChip, glyph } from './glyph.js';
import { arrowData, pathData, route as routed } from './logic/edges.js';
import { edgesOf, place, rows } from './logic/layout.js';
import { enterable, visible, written } from './logic/names.js';
import { childHref, href } from './logic/route.js';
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
  const own = await readLevel(node);
  const chain = own.kind === 'result' ? own.results[0].chain : [];
  const { levels, names } = await readLevels(chain);
  const where = standing(chain, names, 'system');
  const up = href(chain.length === 0 ? { place: 'review' } : { place: 'system', node: chain[chain.length - 2] ?? null });
  if (own.kind !== 'result') return { where, node: frame(chain, levels, stopped(own)), keys: [], up };
  const { children } = own;
  const edges = edgesOf(children);
  const drawn = edges.length > 0 && route.place === 'system';
  const name = node === null ? 'System' : names.get(node) ?? visible(node);
  const readout = drawn ? h('div', { class: 'mread', 'aria-live': 'polite' }, h('p'), h('p')) : null;
  const body = readout ? map(children, edges, readout) : await decisions(node, children);
  /** @type {Key[]} */
  const keys = edges.length > 0 ? [['m', 'map'], ['d', 'decisions'], ['esc', 'up']] : [['esc', 'up']];
  return {
    where,
    node: frame(chain, levels, head(node, name, own.results, edges.length > 0, drawn), readout, body),
    keys,
    up,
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
 * @param {...(Node | null)} page
 * @returns {HTMLElement}
 */
function frame(chain, levels, ...page) {
  return h('div', { class: 'sysw' }, tree(chain, levels),
    h('div', { class: 'scroll mscroll', 'data-scroll': true }, h('div', { class: 'mpage' }, page)));
}

/**
 * The head: the node's name, what waits in it, the switch between its
 * map and its decisions where it has a map, and what the command cut.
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
    .map(([state, count]) => h('span', { class: state === 'prop' ? 'wpl' : `spill ${state}` }, h('b', {}, String(count)), ` ${COUNTED[state]}`));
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
      h('span', { class: 'mwait' }, chips),
      mapped ? h('nav', { class: 'mswitch', 'aria-label': 'Map or decisions' },
        choice(drawn, 'system', 'Map', 'm', null),
        choice(!drawn, 'decisions', 'Decisions', 'd', String(counts.total))) : null),
    cuts(pages));
}

/**
 * A tile or a pill of `child`, a door into it, `light` on its focus and
 * hover and `dim` when they leave.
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
    class: `ctile${pill ? ' p' : ''}${bare ? ' none' : ''}${signal ? ` s-${signal.state}` : ''}`,
    href: childHref(child),
    on: { focus: light, mouseenter: light, blur: dim, mouseleave: dim },
  },
  h('span', { class: 'mtn' }, written(child)),
  h('span', { class: 'mw' },
    signal && signal.state !== 'prop' ? countChip(signal.state, signal.count) : null,
    bare ? null : h('span', { class: 'wt', title: `${child.decisions.total} decisions` }, String(child.decisions.total))),
  enterable(child)
    ? h('span', { class: 'go' }, svg('svg', { class: 'tw', 'aria-hidden': 'true', width: 12, height: 12, viewBox: '0 0 16 16' },
      svg('path', { d: 'M6 3l5 5-5 5', fill: 'none', stroke: 'currentColor', 'stroke-width': 2 })))
    : null);
}

/**
 * The map of `children`: the tiles in their rows, the pills under them,
 * and the drawing of a focused tile's edges, which `readout` reads out.
 * @param {Child[]} children
 * @param {Edge[]} edges
 * @param {HTMLElement} readout
 * @returns {HTMLElement}
 */
function map(children, edges, readout) {
  const loud = children.length <= MAX_TILES
    ? children
    : children.filter((child) => child.decisions.decisions_not_resolving > 0 || child.decisions.asks_first > 0 || child.decisions.revised > 0);
  const tiled = new Set(loud.map((child) => child.address));
  const perRow = Math.max(1, Math.floor((window.innerWidth - 420 + GEOMETRY.columnGap) / (GEOMETRY.tileWidth + GEOMETRY.columnGap)));
  const board = place(rows([...tiled], edges, perRow), GEOMETRY);
  const drawing = svg('svg', { width: board.width, height: board.height, 'aria-hidden': 'true' });
  const surface = h('div', { class: 'map' }, drawing);
  /** @type {Map<string, HTMLAnchorElement>} */
  const tiles = new Map();
  const byAddress = new Map(children.map((child) => [child.address, child]));
  /** @param {Child} child */
  const light = (child) => () => focus({ surface, drawing, tiles, readout }, board, edges, byAddress, child);
  const dim = () => rest({ surface, drawing, tiles, readout });
  for (const child of children) tiles.set(child.address, tile(child, !tiled.has(child.address), light(child), dim));
  for (const child of loud) {
    const box = board.boxes.get(child.address);
    const element = tiles.get(child.address);
    if (!box || !element) continue;
    element.style.left = `${box.x}px`;
    element.style.top = `${box.y}px`;
    element.style.width = `${box.w}px`;
    element.style.height = `${box.h}px`;
    surface.append(element);
  }
  surface.style.width = `${board.width}px`;
  surface.style.height = `${board.height}px`;
  const pills = children.filter((child) => !tiled.has(child.address)).map((child) => tiles.get(child.address));
  return h('div', { class: 'mbox' }, surface, pills.length > 0 ? h('div', { class: 'pills' }, pills) : null);
}

/**
 * The elements a focus on the map writes: the map's surface and drawing,
 * each tile and pill by address, and the readout.
 * @typedef {{ surface: HTMLElement, drawing: SVGSVGElement, tiles: Map<string, HTMLAnchorElement>, readout: HTMLElement }} Board
 */

/**
 * Draw the edges of the tile of `child` and read it out: what it uses
 * and what uses it, by every edge of the level, those to a pill among
 * them, which no edge is drawn to.
 * @param {Board} drawn
 * @param {{ boxes: Map<string, Box>, width: number, height: number }} board
 * @param {Edge[]} edges
 * @param {Map<string, Child>} byAddress
 * @param {Child} child
 */
function focus(drawn, board, edges, byAddress, child) {
  const { address } = child;
  const own = edges.filter((edge) => edge.from === address || edge.to === address);
  const routes = routed(board.boxes, own, address, board);
  drawn.drawing.replaceChildren(...routes.map((edge) => svg('g', { class: `me ${edge.from === address ? 'out' : 'in'}` },
    svg('path', { class: 'ln', d: pathData(edge.points) }),
    svg('path', { class: 'ah', d: arrowData(edge.points) }))));
  drawn.surface.classList.add('focus');
  const near = new Set(own.flatMap((edge) => [edge.from, edge.to]));
  for (const [at, element] of drawn.tiles) {
    element.classList.toggle('lit', at === address);
    element.classList.toggle('near', at !== address && near.has(at));
  }
  /** @param {string} other */
  const nameOf = (other) => {
    const known = byAddress.get(other);
    return known ? written(known) : visible(other);
  };
  const uses = own.filter((edge) => edge.from === address).map((edge) => nameOf(edge.to));
  const users = own.filter((edge) => edge.to === address).map((edge) => nameOf(edge.from));
  const doc = child.module?.doc ?? child.file?.doc;
  drawn.readout.replaceChildren(
    h('p', {}, h('span', { class: 'nm' }, written(child)), doc ? h('span', { class: 'dc' }, doc.text) : null),
    h('p', { class: 'us' },
      uses.length > 0 ? ['uses ', h('b', {}, uses.join(', '))] : 'uses nothing here',
      h('i', {}, '\u00b7'),
      users.length > 0 ? ['used by ', h('b', {}, users.join(', '))] : 'used by nothing here'));
}

/**
 * The map at rest: no edge drawn, nothing lit, nothing read out.
 * @param {Board} drawn
 */
function rest(drawn) {
  drawn.drawing.replaceChildren();
  drawn.surface.classList.remove('focus');
  for (const element of drawn.tiles.values()) element.classList.remove('lit', 'near');
  drawn.readout.replaceChildren(h('p'), h('p'));
}

/**
 * The Decisions view: the decisions at and under the node `node`, those
 * anchored in no one child first, then each child's in the level's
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
  const atNode = here.length > 0 ? group(h('span', { class: 'dgo own' }, 'anchored here, across its children'), here, null) : null;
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
      h('span', { class: 'meta' }, h('span', { class: 'cp mono' }, visible(decision.decision)))))),
    rest);
}
