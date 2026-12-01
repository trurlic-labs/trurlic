// A file: the whole file in one scroll, read top to bottom. Its text comes
// a window of lines at a time, the window the scroll shows asked when its
// lines are missing, and the windows above it after, in order, so its
// colours are known; one window is in flight at a time. Beside the lines,
// a rail along each run of lines a decision's symbol anchors cover, in the
// decision's state; in the margin, each decision of the file as a note at
// the first line it covers, a decision on the file whole at the first line.
// A strip names the definition at the top line. A file the index refused
// is shown unread, with why; a file of no node, which an anchor names
// outside the code tree, is its text alone.

/** @import { MapFrameResult } from './types/routes.js' */
/** @import { View, Where } from './shell.js' */
/** @import { Route } from './route.js' */
/** @import { Token } from './lex.js' */
/** @import { Span } from './margin.js' */
/** @import { Shown } from './lines.js' */
/** @import { State } from './glyph.js' */
/** @import { Stop } from './api.js' */

import { ask } from './api.js';
import { h, visible } from './dom.js';
import { glyph, stateOf } from './glyph.js';
import { languageOf } from './lex.js';
import { Lines, step } from './lines.js';
import { LANES, lanes, pinned, spans } from './margin.js';
import { afterPosition, readAll } from './pages.js';
import { href } from './route.js';
import { cuts, stopped } from './shell.js';
import { readLevels, tree } from './tree.js';

/** A line's height, in pixels, fixed so a line's place is its number. */
const LINE = 20;

/** The lines drawn past the scroll's edges on each side. */
const OVERSCAN = 40;

/** The room above the first line and below the last, in pixels. */
const PAD = 8;

/** The gap between two notes, in pixels. */
const NOTE_GAP = 6;

/** Why the index holds none of a file, in words. @type {Record<MapFrameResult['index_state'], string>} */
const UNREAD = {
  indexed: '',
  too_large: 'unread: too large',
  not_a_file: 'unread: not a file',
  unreadable: 'unread: cannot be read',
  no_thread: 'unread: no thread to index it',
  not_utf8: 'unread: not UTF-8',
  syntax: 'unread: does not parse',
  too_complex: 'unread: too complex',
  too_deep: 'unread: nested too deep',
  grammar: 'unread: no grammar',
  too_many_indentations: 'unread: too many indentations',
};

/** Each token class's CSS class. @type {Record<NonNullable<Token[0]>, string>} */
const CLASSES = { k: 'tk', t: 'tt', f: 'tf', d: 'tdn', s: 'ts', n: 'tnum', c: 'tc', a: 'ta', l: 'tl' };

/**
 * The frame's pages as one: the first page's own fields, each list of
 * every page.
 * @param {MapFrameResult[]} pages
 * @returns {MapFrameResult | null}
 */
function joined(pages) {
  const [first] = pages;
  if (!first) return null;
  return {
    ...first,
    decisions: pages.flatMap((page) => page.decisions),
    on_file: pages.flatMap((page) => page.on_file),
    unspanned_anchors: pages.flatMap((page) => page.unspanned_anchors),
    ranges: pages.flatMap((page) => page.ranges),
    definitions: pages.flatMap((page) => page.definitions),
  };
}

/**
 * The innermost definition of `definitions` whose span holds `line`.
 * @param {MapFrameResult['definitions']} definitions
 * @param {number} line
 * @returns {MapFrameResult['definitions'][number] | undefined}
 */
export function definitionAt(definitions, line) {
  /** @type {MapFrameResult['definitions'][number] | undefined} */
  let inner;
  for (const definition of definitions) {
    const holds = definition.first_line <= line && line <= definition.last_line;
    if (holds && (!inner || definition.last_line - definition.first_line < inner.last_line - inner.first_line)) inner = definition;
  }
  return inner;
}

/**
 * The File place of the file `route.target` names.
 * @param {Route} route
 * @returns {Promise<View>}
 */
export async function file(route) {
  const address = route.target ?? '';
  const read = await readAll('/api/map/frame', { file: address }, afterPosition);
  const frame = read.kind === 'result' ? joined(read.results) : null;
  const chain = frame?.chain ?? [address];
  const { levels, names } = await readLevels(chain.slice(0, -1));
  /** @type {Where} */
  const where = {
    tab: 'system',
    crumbs: [{ label: 'System', href: '#/system' }, ...chain.map((at, depth) => ({
      label: names.get(at) ?? frame?.name ?? at,
      href: href(depth === chain.length - 1 ? 'file' : 'system', at),
    }))],
  };
  const up = chain.length > 1 ? href('system', chain[chain.length - 2] ?? null) : '#/system';
  /** @param {Node[]} content */
  const page = (...content) => h('div', { class: 'sysw' }, tree(chain, levels),
    h('div', { class: 'scroll fsc' }, h('div', { class: 'mpage fpage' }, content)));
  if (read.kind !== 'result') return outside(address, read, page, { where, up });
  if (!frame) return { where, node: page(), keys: [], up };
  const head = h('div', { class: 'mhead' },
    h('div', { class: 'mh1' }, h('h1', {}, h('b', {}, visible(frame.name))), h('span', { class: 'unread' }, UNREAD[frame.index_state])),
    frame.cause ? h('p', { class: 'mread' }, frame.cause) : null,
    cuts(read.results));
  if (frame.line_count === undefined) {
    return { where, node: page(head, h('div', { class: 'fno' }, h('b', {}, 'No text'), frame.cause ?? '')), keys: [['esc', 'up']], up };
  }
  const view = codeView(frame, frame.line_count, address, route.line);
  return { where, node: page(head, view.node), keys: [['n', 'next note'], ['p', 'previous note'], ['esc', 'up']], up, onKey: view.onKey, mounted: view.mounted };
}

/**
 * A file the frame refuses: one an anchor names outside the code tree,
 * shown as its text alone, the index reading none of it; else the
 * frame's refusal.
 * @param {string} address
 * @param {Stop} refused
 * @param {(...content: Node[]) => HTMLElement} page
 * @param {{ where: Where, up: string }} at where the place stands and where `esc` goes
 * @returns {Promise<View>}
 */
async function outside(address, refused, page, at) {
  const first = await ask('/api/text', { file: address });
  if (first.kind !== 'result') return { ...at, node: page(stopped(refused)), keys: [], failed: refused.kind === 'failure' };
  const head = h('div', { class: 'mhead' }, h('div', { class: 'mh1' }, h('h1', {}, h('b', {}, visible(address))),
    h('span', { class: 'unread' }, 'outside the code tree: the index does not read it')));
  /** @type {MapFrameResult} */
  const plain = {
    address, chain: [address], name: address, index_state: 'indexed', total: 0,
    decisions: [], on_file: [], unspanned_anchors: [], ranges: [], definitions: [],
  };
  const view = codeView(plain, first.result.line_count, address, null);
  return { ...at, node: page(head, view.node), keys: [['esc', 'up']], onKey: view.onKey, mounted: view.mounted };
}

/**
 * The code, its rails and its notes, for a file of `count` lines.
 * @param {MapFrameResult} frame
 * @param {number} count
 * @param {string} address
 * @param {number | null} line the line to open at
 * @returns {{ node: HTMLElement, onKey: (key: string) => boolean, mounted: () => void }}
 */
function codeView(frame, count, address, line) {
  const runs = spans(frame.ranges);
  /** @type {Map<string, State>} */
  const states = new Map(frame.decisions.map((decision) => [decision.decision, stateOf(decision)]));
  const numbers = h('div', { class: 'frows' });
  const source = h('div', { class: 'fsrc' });
  const notes = h('div', { class: 'fnotes' });
  const inner = h('div', { class: 'fin' }, h('div', { class: 'fgut' }, numbers, rails(runs, states)), source, notes);
  inner.style.height = `${count * LINE + 2 * PAD}px`;
  const scroller = h('div', { class: 'fcode', tabindex: 0, 'data-scroll': true }, inner);
  const strip = h('div', { class: 'fstrip' });
  const box = h('div', { class: 'fmain' }, strip, scroller);
  const text = new Text(address, new Lines(count, languageOf(frame.name)));
  const lineOf = (/** @type {number} */ top) => Math.max(1, Math.floor((top - PAD) / LINE) + 1);
  const paint = () => {
    if (text.stop) {
      box.replaceChildren(stopped(text.stop));
      return;
    }
    const first = Math.max(0, lineOf(scroller.scrollTop) - 1 - OVERSCAN);
    const last = Math.min(count, lineOf(scroller.scrollTop + scroller.clientHeight) + OVERSCAN);
    const shown = range(first, last);
    numbers.replaceChildren(...shown.map((at) => placed(h('span', { class: `fn${at + 1 === line ? ' hl' : ''}` }, String(at + 1)), at)));
    source.replaceChildren(...shown.map((at) => placed(codeLine(text.lines.shown(at)), at)));
    const top = lineOf(scroller.scrollTop);
    const at = definitionAt(frame.definitions, top);
    strip.replaceChildren(h('span', { class: 'fsp' }, at ? [h('i', {}, `${at.kind} `), h('b', {}, at.path.join('::'))] : ''),
      h('span', { class: 'fsl' }, count === 0 ? 'empty' : `line ${Math.min(top, count)} of ${count}`));
    text.need(first, last, paint);
  };
  const pins = noteLines(frame, runs);
  const go = (/** @type {1 | -1} */ way) => {
    const to = step(pins.map((pin) => pin.line), lineOf(scroller.scrollTop), way);
    if (to === undefined) return false;
    scroller.scrollTop = (to - 1) * LINE;
    return true;
  };
  return {
    node: h('div', { class: 'fbox' }, box),
    onKey: (key) => (key === 'n' ? go(1) : key === 'p' ? go(-1) : false),
    mounted: () => {
      notes.replaceChildren(...pins.map((pin) => note(pin, frame, states)));
      const heights = [...notes.children].map((child) => child.getBoundingClientRect().height);
      const tops = pinned(pins.map((pin, at) => ({ top: (pin.line - 1) * LINE + PAD, height: heights[at] ?? LINE })), NOTE_GAP);
      [...notes.children].forEach((child, at) => {
        if (child instanceof HTMLElement) child.style.top = `${tops[at] ?? 0}px`;
      });
      const bottom = Math.max(count * LINE + 2 * PAD, ...tops.map((top, at) => top + (heights[at] ?? 0)));
      inner.style.height = `${bottom}px`;
      if (line !== null) scroller.scrollTop = Math.max(0, (line - 4) * LINE);
      scroller.addEventListener('scroll', paint, { passive: true });
      paint();
    },
  };
}

/**
 * The numbers `first` to `last`, the second left out.
 * @param {number} first
 * @param {number} last
 * @returns {number[]}
 */
function range(first, last) {
  return Array.from({ length: Math.max(0, last - first) }, (_, at) => first + at);
}

/**
 * `element` placed at the line of position `at`.
 * @param {HTMLElement} element
 * @param {number} at
 * @returns {HTMLElement}
 */
function placed(element, at) {
  element.style.top = `${at * LINE + PAD}px`;
  return element;
}

/**
 * A line of code: its tokens coloured, plain while what the line before
 * leaves open is not known, empty until its window comes; a line a window
 * cut says how many bytes of it are not shown.
 * @param {Shown | null} shown
 * @returns {HTMLElement}
 */
function codeLine(shown) {
  if (shown === null) return h('div', { class: 'cl' });
  const tokens = shown.tokens ?? [[null, shown.text]];
  return h('div', { class: 'cl' },
    tokens.map(([cls, text]) => (cls === null ? text : h('span', { class: CLASSES[cls] }, text))),
    shown.cut === null ? null : h('span', { class: 'cut' }, ` ${shown.cut} more bytes of this line not shown`));
}

/** A file's text, asked a window at a time: the one the scroll shows, then those above it. */
class Text {
  /** The lines a window held last: how far above a hole a window is asked. */
  windowLength = 0;
  asking = false;
  /** The refusal or failure that stopped the asking. @type {Stop | null} */
  stop = null;

  /**
   * @param {string} address
   * @param {Lines} lines
   */
  constructor(address, lines) {
    this.address = address;
    this.lines = lines;
  }

  /**
   * Ask a window for the lines `first` to `last`, `last` left out, or,
   * when none of them is missing, for the first line above them that is,
   * so they can be coloured; `then` once it came. One window is asked at
   * a time, and none after a refusal or a failure.
   * @param {number} first
   * @param {number} last
   * @param {() => void} then
   */
  need(first, last, then) {
    if (this.asking || this.stop) return;
    const from = this.lines.askFrom(first, last, this.windowLength) ?? this.lines.missing(0, first);
    if (from === undefined) return;
    this.asking = true;
    ask('/api/text', { file: this.address, from_position: from }).then((answer) => {
      this.asking = false;
      if (answer.kind === 'result') {
        this.windowLength = answer.result.lines.length;
        this.lines.take(answer.result.first_line - 1, answer.result.lines, answer.result.cut_bytes);
      } else {
        this.stop = answer;
      }
      then();
    });
  }
}

/**
 * The rails of the decisions' runs of lines, each in its lane and its
 * decision's state; a run past the lanes is not drawn.
 * @param {Map<string, Span[]>} runs
 * @param {Map<string, State>} states
 * @returns {HTMLElement}
 */
function rails(runs, states) {
  const all = [...runs].flatMap(([decision, own]) => own.map((span) => ({ ...span, decision })));
  const drawn = lanes(all).filter((rail) => rail.lane < LANES).map((rail) => {
    const element = h('a', { class: `frl t-${states.get(rail.decision) ?? 'acc'}`, href: href('decision', rail.decision), title: rail.decision, 'aria-label': rail.decision });
    element.style.top = `${(rail.first - 1) * LINE + PAD}px`;
    element.style.height = `${(rail.last - rail.first + 1) * LINE}px`;
    element.style.setProperty('--lane', String(rail.lane));
    return element;
  });
  return h('div', { class: 'frails' }, drawn);
}

/** @typedef {{ decision: string, line: number }} Pin */

/**
 * Where each decision of `frame` is pinned: at the first line of its
 * first run, or at the first line when it covers the file whole or no
 * line; in the order of their lines.
 * @param {MapFrameResult} frame
 * @param {Map<string, Span[]>} runs
 * @returns {Pin[]}
 */
function noteLines(frame, runs) {
  return frame.decisions
    .map((decision) => ({ decision: decision.decision, line: runs.get(decision.decision)?.[0]?.first ?? 1 }))
    .sort((a, b) => a.line - b.line);
}

/**
 * A decision's note: its state, its name and its choice, and an anchor
 * of it that spans no line, struck with its finding.
 * @param {Pin} pin
 * @param {MapFrameResult} frame
 * @param {Map<string, State>} states
 * @returns {HTMLElement}
 */
function note(pin, frame, states) {
  const decision = frame.decisions.find((listed) => listed.decision === pin.decision);
  const state = states.get(pin.decision) ?? 'acc';
  const loose = frame.unspanned_anchors.filter((anchor) => anchor.decision === pin.decision)
    .map((anchor) => h('span', { class: 'nu' }, h('s', {}, anchor.anchor), ` ${anchor.finding.kind}`));
  return h('a', { class: `fnote t-${state}`, href: href('decision', pin.decision) },
    h('span', { class: 'nh' }, glyph(state), h('span', { class: 'cp' }, pin.decision)),
    h('span', { class: 'nc' }, decision?.choice ?? ''), loose);
}
