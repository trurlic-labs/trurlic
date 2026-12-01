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
/** @import { Route } from './route.js' */
/** @import { Box, Edge } from './layout.js' */
/** @import { Child } from './tree.js' */
/** @import { State } from './glyph.js' */
/** @import { Stop } from './api.js' */

import { chevron, h, kbd, svg, visible } from './dom.js';
import { route as routed, pathData } from './edges.js';
import { COUNTED, countChip, glyph, signalOf, stateOf } from './glyph.js';
import { place, rows } from './layout.js';
import { afterPosition, readAll } from './pages.js';
import { href } from './route.js';
import { cuts, stopped } from './shell.js';
import { childHref, enterable, readLevel, readLevels, tree, written } from './tree.js';

/** The children a map shows all as tiles. */
const MAX_TILES = 12;

/** The rows of a group of the Decisions view before it sends on to its child. */
const GROUP_ROWS = 5;

/** The board's geometry, in pixels. */
const GEOMETRY = { tileWidth: 240, tileHeight: 36, columnGap: 40, rowGap: 34, pitch: 20 };

/** @typedef {MapDecisionsResult['decisions'][number]} Listed */

/**
 * The edges among `children` the command gives: a module's or a file's
 * imports into a sibling that carry a dependency, and the crates a
 * crate's dependencies name.
 * @param {Child[]} children
 * @returns {Edge[]}
 */
export function edgesOf(children) {
  return children.flatMap((child) => {
    const imports = child.module?.imports.siblings ?? child.file?.imports.siblings ?? [];
    return [
      ...imports.filter((edge) => edge.count > 0).map((edge) => ({ from: child.address, to: edge.to })),
      ...(child.crate?.crates ?? []).map((to) => ({ from: child.address, to })),
    ];
  });
}

/**
 * The System place: the map, or with `route.place` `decisions` the
 * Decisions view, of the node `route.target` names, the top for none.
 * @param {Route} route
 * @returns {Promise<View>}
 */
export async function system(route) {
  const node = route.target;
  const own = await readLevel(node);
  const chain = own.kind === 'result' ? own.results[0]?.chain ?? [] : [];
  const { levels, names } = await readLevels(chain);
  /** @type {Where} */
  const where = { tab: 'system', crumbs: [{ label: 'System', href: '#/system' }, ...chain.map((at) => ({ label: names.get(at) ?? at, href: href('system', at) }))] };
  const up = chain.length > 1 ? href('system', chain[chain.length - 2] ?? null) : chain.length === 1 ? '#/system' : '#/review';
  if (own.kind !== 'result') return { where, node: frame(chain, levels, stopped(own)), keys: [], up };
  const children = own.results.flatMap((page) => page.children);
  const edges = edgesOf(children);
  const drawn = edges.length > 0 && route.place === 'system';
  const name = node === null ? 'System' : names.get(node) ?? visible(node);
  /** @type {{ node: HTMLElement, mounted?: () => void }} */
  const body = drawn ? map(children, edges) : await decisions(node, children);
  /** @type {Key[]} */
  const keys = edges.length > 0 ? [['m', 'map'], ['d', 'decisions'], ['esc', 'up']] : [['esc', 'up']];
  const view = {
    where,
    node: frame(chain, levels, head(node, name, own.results, edges.length > 0, drawn), body.node),
    keys,
    up,
    /** @param {string} key */
    onKey: (key) => {
      if (edges.length === 0 || (key !== 'm' && key !== 'd')) return false;
      location.hash = href(key === 'm' ? 'system' : 'decisions', node);
      return true;
    },
  };
  return body.mounted ? { ...view, mounted: body.mounted } : view;
}

/**
 * The place's element: the tree, and the page beside it.
 * @param {string[]} chain
 * @param {Array<Child[] | Stop>} levels
 * @param {...Node} page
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
 * @param {MapResult[]} pages
 * @param {boolean} mapped
 * @param {boolean} drawn
 * @returns {HTMLElement}
 */
function head(node, name, pages, mapped, drawn) {
  const counts = pages[0]?.decisions;
  /** @type {Array<[State, number]>} */
  const waiting = counts ? [['unres', counts.decisions_not_resolving], ['ask', counts.asks_first], ['rev', counts.revised]] : [];
  const chips = waiting.filter(([, count]) => count > 0)
    .map(([state, count]) => h('span', { class: `spill ${state}` }, h('b', {}, String(count)), ` ${COUNTED[state]}`));
  const proposed = counts && counts.proposed > 0 ? h('span', { class: 'wpl' }, h('b', {}, String(counts.proposed)), ' proposed') : null;
  /**
   * @param {boolean} on
   * @param {'system' | 'decisions'} place
   * @param {string} label
   * @param {string} key
   * @param {string | null} count
   */
  const choice = (on, place, label, key, count) => h('a', {
    class: on ? 'on' : '', href: href(place, node), 'aria-current': on ? 'page' : false,
  }, label, count === null ? null : h('span', { class: 'ct' }, count), kbd(key));
  return h('div', { class: 'mhead' },
    h('div', { class: 'mh1' },
      h('h1', {}, h('b', {}, name)),
      h('span', { class: 'mwait' }, chips, proposed),
      mapped ? h('nav', { class: 'mswitch', 'aria-label': 'Map or decisions' },
        choice(drawn, 'system', 'Map', 'm', null),
        choice(!drawn, 'decisions', 'Decisions', 'd', String(counts?.total ?? 0))) : null),
    cuts(pages),
    h('div', { class: 'mread', id: 'readout', 'aria-live': 'polite' }, h('p'), h('p')));
}

/**
 * A tile or a pill of `child`, a door into it.
 * @param {Child} child
 * @param {boolean} pill
 * @returns {HTMLAnchorElement}
 */
function tile(child, pill) {
  const signal = signalOf(child.decisions);
  const bare = child.decisions.total === 0;
  return h('a', {
    class: `ctile${pill ? ' p' : ''}${enterable(child) ? ' dir' : ''}${bare ? ' none' : ''}${signal ? ` s-${signal.state}` : ''}`,
    href: childHref(child),
    'data-address': child.address,
  },
  h('span', { class: 'mtn' }, written(child)),
  h('span', { class: 'mw' },
    signal && signal.state !== 'prop' ? countChip(signal.state, signal.count) : null,
    bare ? null : h('span', { class: 'wt', title: `${child.decisions.total} decisions` }, String(child.decisions.total))),
  enterable(child) ? h('span', { class: 'go' }, chevron()) : null);
}

/**
 * The map of `children`: the tiles in their rows, the pills under them,
 * and the drawing of a focused tile's edges.
 * @param {Child[]} children
 * @param {Edge[]} edges
 * @returns {{ node: HTMLElement, mounted: () => void }}
 */
function map(children, edges) {
  const loud = children.length <= MAX_TILES
    ? children
    : children.filter((child) => child.decisions.decisions_not_resolving > 0 || child.decisions.asks_first > 0 || child.decisions.revised > 0);
  const tiled = new Set(loud.map((child) => child.address));
  const perRow = Math.max(1, Math.floor((window.innerWidth - 420 + GEOMETRY.columnGap) / (GEOMETRY.tileWidth + GEOMETRY.columnGap)));
  const board = place(rows([...tiled], edges, perRow), GEOMETRY);
  const drawing = svg('svg', { width: board.width, height: board.height, 'aria-hidden': 'true' });
  const tiles = loud.flatMap((child) => {
    const box = board.boxes.get(child.address);
    if (!box) return [];
    const element = tile(child, false);
    element.style.left = `${box.x}px`;
    element.style.top = `${box.y}px`;
    element.style.width = `${box.w}px`;
    element.style.height = `${box.h}px`;
    return [element];
  });
  const surface = h('div', { class: 'map' }, drawing, tiles);
  surface.style.width = `${board.width}px`;
  surface.style.height = `${board.height}px`;
  const pills = children.filter((child) => !tiled.has(child.address)).map((child) => tile(child, true));
  const node = h('div', { class: 'mbox' }, surface, pills.length > 0 ? h('div', { class: 'pills' }, pills) : null);
  const byAddress = new Map(children.map((child) => [child.address, child]));
  const mounted = () => {
    for (const element of node.querySelectorAll('.ctile')) {
      const address = element.getAttribute('data-address') ?? '';
      const light = () => focus(node, drawing, board, edges, byAddress, address);
      element.addEventListener('focus', light);
      element.addEventListener('mouseenter', light);
      element.addEventListener('blur', () => rest(node, drawing));
      element.addEventListener('mouseleave', () => rest(node, drawing));
    }
  };
  return { node, mounted };
}

/**
 * Draw the edges of the tile at `address` and read it out: what it uses
 * and what uses it, by every edge of the level, those to a pill among
 * them, which no edge is drawn to.
 * @param {HTMLElement} node the map's box
 * @param {SVGSVGElement} drawing
 * @param {{ boxes: Map<string, Box>, width: number, height: number }} board
 * @param {Edge[]} edges
 * @param {Map<string, Child>} byAddress
 * @param {string} address
 */
function focus(node, drawing, board, edges, byAddress, address) {
  const own = edges.filter((edge) => edge.from === address || edge.to === address);
  const routes = routed(board.boxes, own, address, board);
  drawing.replaceChildren(...routes.map((edge) => svg('g', { class: `me ${edge.from === address ? 'out' : 'in'}` },
    svg('path', { class: 'ln', d: pathData(edge.points) }),
    arrowHead(edge.points))));
  node.querySelector('.map')?.classList.add('focus');
  const near = new Set(own.flatMap((edge) => [edge.from, edge.to]));
  for (const element of node.querySelectorAll('.ctile')) {
    const at = element.getAttribute('data-address') ?? '';
    element.classList.toggle('lit', at === address);
    element.classList.toggle('near', at !== address && near.has(at));
  }
  const child = byAddress.get(address);
  /** @param {string} other */
  const nameOf = (other) => {
    const known = byAddress.get(other);
    return known ? written(known) : visible(other);
  };
  const uses = own.filter((edge) => edge.from === address).map((edge) => nameOf(edge.to));
  const users = own.filter((edge) => edge.to === address).map((edge) => nameOf(edge.from));
  const doc = child?.module?.doc ?? child?.file?.doc;
  node.ownerDocument.getElementById('readout')?.replaceChildren(
    h('p', {}, h('span', { class: 'nm' }, child ? written(child) : visible(address)), doc ? h('span', { class: 'dc' }, doc.text) : null),
    h('p', { class: 'us' },
      uses.length > 0 ? ['uses ', h('b', {}, uses.join(', '))] : 'uses nothing here',
      h('i', {}, '\u00b7'),
      users.length > 0 ? ['used by ', h('b', {}, users.join(', '))] : 'used by nothing here'));
}

/**
 * The arrowhead at the end of `points`.
 * @param {Array<[number, number]>} points
 * @returns {SVGPathElement | null}
 */
function arrowHead(points) {
  const end = points[points.length - 1];
  const before = points[points.length - 2];
  if (!end || !before) return null;
  const down = end[1] >= before[1] ? 1 : -1;
  const [x, y] = end;
  return svg('path', { class: 'ah', d: `M${x - 4},${y - 6 * down} L${x},${y} L${x + 4},${y - 6 * down} Z` });
}

/**
 * The map at rest: no edge drawn, nothing lit.
 * @param {HTMLElement} node
 * @param {SVGSVGElement} drawing
 */
function rest(node, drawing) {
  drawing.replaceChildren();
  node.querySelector('.map')?.classList.remove('focus');
  for (const element of node.querySelectorAll('.ctile')) element.classList.remove('lit', 'near');
  node.ownerDocument.getElementById('readout')?.replaceChildren(h('p'), h('p'));
}

/**
 * The Decisions view: the decisions at and under the node `node`, those
 * anchored in no one child first, then each child's in the level's
 * order, the first `GROUP_ROWS` of a child's and a door to the rest.
 * @param {string | null} node
 * @param {Child[]} children
 * @returns {Promise<{ node: HTMLElement }>}
 */
async function decisions(node, children) {
  const read = await readAll('/api/map/decisions', node === null ? {} : { node }, afterPosition);
  if (read.kind !== 'result') return { node: stopped(read) };
  const listed = read.results.flatMap((page) => page.decisions);
  const here = listed.filter((decision) => decision.children.length === 0);
  const groups = children.map((child) => {
    const own = listed.filter((decision) => decision.children.includes(child.address));
    if (own.length === 0) return null;
    const rest = own.length > GROUP_ROWS
      ? h('a', { class: 'more', href: enterable(child) ? href('decisions', child.address) : childHref(child) }, `the rest in ${written(child)}`)
      : null;
    return group(h('a', { class: 'dgo', href: childHref(child) }, written(child)), own.slice(0, GROUP_ROWS), rest);
  });
  const atNode = here.length > 0 ? group(h('span', { class: 'dgo own' }, 'anchored here, across its children'), here, null) : null;
  return { node: h('div', { class: 'lvdec' }, cuts(read.results), atNode, groups) };
}

/**
 * A group of the Decisions view under its head.
 * @param {HTMLElement} label
 * @param {Listed[]} listed
 * @param {HTMLElement | null} rest
 * @returns {HTMLElement}
 */
function group(label, listed, rest) {
  return h('section', { class: 'dgrp' }, h('h2', { class: 'dgh' }, label),
    h('div', { class: 'rows' }, listed.map((decision) => h('a', { class: 'ql', href: href('decision', decision.decision) },
      glyph(stateOf(decision)),
      h('span', { class: 'tx' }, h('span', { class: 'ch' }, decision.choice)),
      h('span', { class: 'meta' }, h('span', { class: 'cp mono' }, visible(decision.decision)))))),
    rest);
}
