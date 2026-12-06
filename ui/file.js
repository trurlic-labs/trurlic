// A file: the whole file in one scroll, read top to bottom. Its text comes
// a window of lines at a time, the window the scroll shows asked when its
// lines are missing, and the windows above it after, in order, so its
// colours are known; one window is in flight at a time. Beside the lines,
// a rail along each run of lines a decision's symbol anchors cover, in the
// decision's state; in the margin, each decision of the file as a note at
// the first line it covers, a decision on the file whole at the first line.
// A strip names the definition at the top line. In the gutter, the lines
// the change under review wrote, amber and hatched where no decision covers
// them, and with its changes only every other stretch folded into one row.
// An accepted decision whose code the change touched is drawn `~`. A file
// the index refused or no read took is shown unread, with why; a file the
// walk does not take, which an anchor names, is its text alone.

/** @import { MapFrameResult } from './types/routes.js' */
/** @import { Run } from './logic/fold.js' */
/** @import { Key, View } from './shell.js' */
/** @import { Token } from './logic/lex.js' */
/** @import { Drawn, Span } from './logic/margin.js' */
/** @import { Shown as LineShown } from './logic/lines.js' */
/** @import { State } from './logic/state.js' */
/** @import { Stop } from './logic/query.js' */

import { ask } from './api.js';
import { hunksOf, touchedDecisions, touchedFiles } from './change.js';
import { h } from './dom.js';
import { stateGlyph } from './glyph.js';
import { chainOf, nameOf } from './logic/address.js';
import { Rows, changedLines } from './logic/fold.js';
import { languageOf } from './logic/lex.js';
import { Lines } from './logic/lines.js';
import { LANES, LINE, PAD, definitionAt, lanes, lineOf, linesToDraw, pinned, spans, stepTop, topOf } from './logic/margin.js';
import { marks, visible } from './logic/names.js';
import { href, upFrom } from './logic/route.js';
import { stateOf } from './logic/state.js';
import { afterPosition, readAll, readLevels } from './pages.js';
import { cuts, stopped } from './shell.js';
import { standing, tree } from './tree.js';

/** The gap between two notes, in pixels. */
const NOTE_GAP = 6;

/** Why the index holds none of a file, in words. @type {Record<MapFrameResult['index_state'], string>} */
const UNREAD = {
  indexed: '',
  not_read: 'not read',
  not_walked: 'not walked: the index does not read it',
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
 * every page; the unresolved imports on every page or on none.
 * @param {[MapFrameResult, ...MapFrameResult[]]} pages
 * @returns {MapFrameResult}
 */
function joined(pages) {
  const [first] = pages;
  return {
    ...first,
    decisions: pages.flatMap((page) => page.decisions),
    on_file: pages.flatMap((page) => page.on_file),
    unspanned_anchors: pages.flatMap((page) => page.unspanned_anchors),
    ranges: pages.flatMap((page) => page.ranges),
    definitions: pages.flatMap((page) => page.definitions),
    ...(first.unresolved_imports && { unresolved_imports: pages.flatMap((page) => page.unresolved_imports ?? []) }),
  };
}

/**
 * The File place of the file `route` names, opened at its line or at its
 * top, whole or its changes only: its code with its notes where the frame
 * says its text is given, its notes alone where it is not.
 * @param {{ file: string, line: number | null, changes: boolean }} route
 * @returns {Promise<View>}
 */
export async function file(route) {
  const address = route.file;
  const [read, change, hunks, touched] = await Promise.all([
    readAll('/api/map/frame', { file: address }, afterPosition), touchedFiles(), hunksOf(address), touchedDecisions()]);
  const chain = chainOf(address);
  const levels = await readLevels(chain.slice(0, -1));
  const where = standing(chain, levels);
  const above = upFrom(chain, levels);
  const up = above === null ? {} : { up: above };
  /** @param {Node[]} content */
  const page = (...content) => h('div', { class: 'sysw' }, tree(chain, levels, change),
    h('div', { class: 'scroll fsc' }, h('div', { class: 'mpage fpage' }, content)));
  if (read.kind !== 'result') return { where, node: page(stopped(read)), keys: [['esc', 'up']], ...up };
  const frame = joined(read.results);
  const changed = Array.isArray(hunks) && hunks.length > 0 ? hunks : null;
  const head = h('div', { class: 'mhead' },
    h('div', { class: 'mh1' }, h('h1', {}, h('b', {}, visible(nameOf(frame.address)))),
      h('span', { class: 'mmk' }, marks(frame).join(' \u00b7 ')),
      h('span', { class: 'unread' }, UNREAD[frame.index_state]),
      changed === null ? null : h('a', { class: `fchg${route.changes ? ' on' : ''}`, href: href({ ...route, place: 'file', changes: !route.changes }), 'aria-pressed': route.changes ? 'true' : 'false' }, 'Changes only')),
    frame.cause ? h('p', { class: 'mread' }, frame.cause) : null,
    cuts(read.results),
    Array.isArray(hunks) ? null : stopped(hunks),
    touched instanceof Set || !Array.isArray(hunks) ? null : stopped(touched));
  const shown = { states: statesOf(frame), touched: touched instanceof Set ? touched : new Set() };
  if (!frame.text_given) {
    const notes = frame.decisions.map((decision) => note({ decision: decision.decision, line: 1 }, frame, shown));
    return { where, node: page(head, h('div', { class: 'fno' }, h('b', {}, 'No text'), frame.cause ?? ''), h('div', { class: 'fnolist' }, notes)), keys: [['esc', 'up']], ...up };
  }
  const count = frame.line_count ?? await lineCount(address);
  if (typeof count !== 'number') return { where, node: page(head, stopped(count)), keys: [['esc', 'up']], ...up };
  const rows = new Rows(count, route.changes ? changed : null);
  const view = codeView(frame, count, address, route.line, rows, changed ?? [], shown);
  /** @type {Key[]} */
  const keys = [['n', 'next note'], ['p', 'previous note'], ...(changed === null ? [] : [/** @type {Key} */ (['c', 'changes only'])]), ['esc', 'up']];
  /** @param {string} key */
  const onKey = (key) => {
    if (key !== 'c' || changed === null) return view.onKey(key);
    location.hash = href({ ...route, place: 'file', changes: !route.changes });
    return true;
  };
  return { where, node: page(head, view.node), keys, ...up, onKey, mounted: view.mounted };
}

/**
 * The lines of the file at `address` that the text route counts, read from
 * its first window: what a frame of a file the walk does not take, whose
 * lines the index never read, leaves unsaid.
 * @param {string} address
 * @returns {Promise<number | Stop>}
 */
async function lineCount(address) {
  const first = await ask('/api/text', { file: address });
  return first.kind === 'result' ? first.result.line_count : first;
}

/**
 * How the decisions of a file are drawn: each one's state, by name, and
 * those whose code the change touched.
 * @typedef {{ states: Map<string, State>, touched: Set<string> }} Shown
 */

/**
 * The state of each decision `frame` names, by name.
 * @param {MapFrameResult} frame
 * @returns {Map<string, State>}
 */
function statesOf(frame) {
  return new Map(frame.decisions.map((decision) => [decision.decision, stateOf(decision)]));
}

/**
 * The code, its rails and its notes, for a file of `count` lines shown as
 * `rows`, the lines `hunks` wrote marked.
 * @param {MapFrameResult} frame
 * @param {number} count
 * @param {string} address
 * @param {number | null} line the line to open at
 * @param {Rows} rows
 * @param {Array<Run & { uncovered: Run[] }>} hunks
 * @param {Shown} shown
 * @returns {{ node: HTMLElement, onKey: (key: string) => boolean, mounted: () => void }}
 */
function codeView(frame, count, address, line, rows, hunks, shown) {
  const runs = spans(frame.ranges);
  const { written, uncovered } = changedLines(hunks);
  const numbers = h('div', { class: 'frows' });
  const source = h('div', { class: 'fsrc' });
  const notes = h('div', { class: 'fnotes' });
  const inner = h('div', { class: 'fin' }, h('div', { class: 'fgut' }, numbers, rails(runs, shown.states, rows)), source, notes);
  inner.style.height = `${rows.length * LINE + 2 * PAD}px`;
  const scroller = h('div', { class: 'fcode', tabindex: 0, 'data-scroll': true }, inner);
  const strip = h('div', { class: 'fstrip' });
  const box = h('div', { class: 'fmain' }, strip, scroller);
  const text = new Text(address, new Lines(count, languageOf(nameOf(frame.address))));
  /** @type {Drawn | null} */
  let drawn = null;
  let top = 0;
  /** The class of line `at`'s number: where the page opened, what the change wrote. @param {number} at */
  const numberClass = (at) => `fn${at === line ? ' hl' : ''}${uncovered.has(at) ? ' uncovered' : written.has(at) ? ' written' : ''}`;
  /** Draw the rows of `drawing`. @param {Drawn} drawing */
  const draw = (drawing) => {
    drawn = drawing;
    const all = Array.from({ length: drawing.last - drawing.first }, (_, at) => drawing.first + at);
    numbers.replaceChildren(...all.map((at) => {
      const row = rows.row(at);
      return placed('line' in row ? h('span', { class: numberClass(row.line) }, String(row.line)) : h('span', { class: 'fn fold' }, '\u22ef'), at);
    }));
    source.replaceChildren(...all.map((at) => {
      const row = rows.row(at);
      return placed('line' in row ? codeLine(text.lines.shown(row.line - 1)) : h('div', { class: 'cl fold' }, `${row.last - row.first + 1} lines unchanged`), at);
    }));
  };
  /** Draw what the scroll shows where it changed, and ask for the lines it lacks; `fresh` when lines came. @param {boolean} fresh */
  const paint = (fresh) => {
    if (text.stop) {
      box.replaceChildren(stopped(text.stop));
      return;
    }
    const drawing = linesToDraw(drawn, scroller.scrollTop, scroller.clientHeight, rows.length);
    if (fresh || drawing !== drawn) draw(drawing);
    const shownTop = rows.firstLine(lineOf(scroller.scrollTop) - 1);
    if (shownTop !== top) {
      top = shownTop;
      const at = definitionAt(frame.definitions, top);
      strip.replaceChildren(h('span', { class: 'fsp' }, at ? [h('i', {}, `${at.kind} `), h('b', {}, visible(at.path.join('::')))] : ''),
        h('span', { class: 'fsl' }, count === 0 ? 'empty' : `line ${Math.min(top, count)} of ${count}`));
    }
    // The lines of the rows drawn, the folded among them, which colour the lines after.
    const last = drawing.last < rows.length ? rows.firstLine(drawing.last) - 1 : count;
    text.need(rows.firstLine(drawing.first) - 1, last, () => paint(true));
  };
  const pins = noteLines(frame, runs);
  /** The row of `line`, counted from 1, as a line's place is. @param {number} at */
  const rowOf = (at) => rows.of(at) + 1;
  const go = (/** @type {1 | -1} */ way) => {
    const to = stepTop(pins.map((pin) => rowOf(pin.line)), scroller.scrollTop, way);
    if (to === undefined) return false;
    scroller.scrollTop = to;
    return true;
  };
  return {
    node: h('div', { class: 'fbox' }, box),
    onKey: (key) => (key === 'n' ? go(1) : key === 'p' ? go(-1) : false),
    mounted: () => {
      notes.replaceChildren(...pins.map((pin) => note(pin, frame, shown)));
      const heights = [...notes.children].map((child) => child.getBoundingClientRect().height);
      const tops = pinned(pins.map((pin, at) => ({ top: topOf(rowOf(pin.line)), height: heights[at] ?? LINE })), NOTE_GAP);
      [...notes.children].forEach((child, at) => {
        if (child instanceof HTMLElement) child.style.top = `${tops[at] ?? 0}px`;
      });
      const bottom = Math.max(rows.length * LINE + 2 * PAD, ...tops.map((top, at) => top + (heights[at] ?? 0)));
      inner.style.height = `${bottom}px`;
      if (line !== null) scroller.scrollTop = topOf(Math.max(1, rowOf(line) - 3));
      scroller.addEventListener('scroll', () => paint(false), { passive: true });
      paint(true);
    },
  };
}

/**
 * `element` placed at the line of position `at`.
 * @param {HTMLElement} element
 * @param {number} at
 * @returns {HTMLElement}
 */
function placed(element, at) {
  element.style.top = `${topOf(at + 1)}px`;
  return element;
}

/**
 * A line of code: its tokens coloured, plain while what the line before
 * leaves open is not known, empty until its window comes; a line a window
 * cut says how many bytes of it are not shown.
 * @param {LineShown | null} shown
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
 * decision's state, from the row of its first line to the row of its
 * last; a run past the lanes is not drawn.
 * @param {Map<string, Span[]>} runs
 * @param {Map<string, State>} states
 * @param {Rows} rows
 * @returns {HTMLElement}
 */
function rails(runs, states, rows) {
  const all = [...runs].flatMap(([decision, own]) => own.map((span) => ({ ...span, decision })));
  const drawn = lanes(all).filter((rail) => rail.lane < LANES).map((rail) => {
    const element = h('a', { class: `frl ${states.get(rail.decision) ?? 'acc'}`, href: href({ place: 'decision', name: rail.decision }), title: visible(rail.decision), 'aria-label': visible(rail.decision) });
    element.style.top = `${topOf(rows.of(rail.first) + 1)}px`;
    element.style.height = `${(rows.of(rail.last) - rows.of(rail.first) + 1) * LINE}px`;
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
 * A decision's note: its state, `~` where it is accepted and the change
 * touched its code, its name and its choice, and an anchor of it that
 * spans no line, struck with its finding.
 * @param {Pin} pin
 * @param {MapFrameResult} frame
 * @param {Shown} shown
 * @returns {HTMLElement}
 */
function note(pin, frame, shown) {
  const decision = frame.decisions.find((listed) => listed.decision === pin.decision);
  const state = shown.states.get(pin.decision) ?? 'acc';
  const loose = frame.unspanned_anchors.filter((anchor) => anchor.decision === pin.decision)
    .map((anchor) => h('span', { class: 'nu' }, h('s', {}, visible(anchor.anchor)), ` ${anchor.finding.kind}`));
  return h('a', { class: `fnote ${state}`, href: href({ place: 'decision', name: pin.decision }) },
    h('span', { class: 'nh' }, stateGlyph(state, shown.touched.has(pin.decision)), h('span', { class: 'cp' }, visible(pin.decision))),
    h('span', { class: 'nc' }, decision?.choice ?? ''), loose);
}
