// Where a file's lines, rails and notes go: placing alone. Every line is
// `LINE` pixels tall, so a line's place is its number. A decision's spans
// are the runs of the frame's ranges that list it; each span is a rail in
// the gutter, in the lowest lane free along it, rails taken by their first
// line and the longest first, so nesting reads as brackets. A note wants
// the top of its line and slides under the note above where they meet.
// The strip over the text names the innermost definition at its top line.

/** @import { MapFrameResult } from '../types/routes.js' */

/** A line's height, in pixels. */
export const LINE = 20;

/** The room above the first line and below the last, in pixels. */
export const PAD = 8;

/** The lines drawn past the scroll's edges on each side. */
const OVERSCAN = 40;

/** The lines at positions `first` to `last`, `last` left out. @typedef {{ first: number, last: number }} Drawn */

/**
 * The top of line `line`, counted from 1, in pixels.
 * @param {number} line
 * @returns {number}
 */
export function topOf(line) {
  return (line - 1) * LINE + PAD;
}

/**
 * The line at `top` pixels, counted from 1; the first for any top above it.
 * @param {number} top
 * @returns {number}
 */
export function lineOf(top) {
  return Math.max(1, Math.floor((top - PAD) / LINE) + 1);
}

/**
 * The lines to draw for a view `height` pixels tall scrolled to `top`
 * over `count` lines: `drawn` while it holds every line in view, else the
 * lines in view and `OVERSCAN` more on each side, so a scroll redraws once
 * in `OVERSCAN` lines.
 * @param {Drawn | null} drawn
 * @param {number} top
 * @param {number} height
 * @param {number} count
 * @returns {Drawn}
 */
export function linesToDraw(drawn, top, height, count) {
  const first = lineOf(top) - 1;
  const last = Math.min(count, lineOf(top + height));
  if (drawn && drawn.first <= first && last <= drawn.last) return drawn;
  return { first: Math.max(0, first - OVERSCAN), last: Math.min(count, last + OVERSCAN) };
}

/**
 * The scroll top a step through the notes goes to from the scroll top
 * `top`: the first note's line below the line at the top, `way` 1, or the
 * last above it, `way` -1, put at the top; `undefined` when none is.
 * @param {number[]} lines the notes' lines, in order
 * @param {number} top
 * @param {1 | -1} way
 * @returns {number | undefined}
 */
export function stepTop(lines, top, way) {
  const shown = lineOf(top);
  const to = way > 0 ? lines.find((line) => line > shown) : lines.findLast((line) => line < shown);
  return to === undefined ? undefined : topOf(to);
}

/** The lanes of rails a gutter draws: a rail past them is not drawn. */
export const LANES = 3;

/** @typedef {{ first: number, last: number }} Span */

/**
 * Each decision's spans in `ranges`: the runs of consecutive ranges that
 * list it, by name, in the order of their lines.
 * @param {Array<{ first_line: number, last_line: number, decisions: Array<{ decision: string }> }>} ranges
 * @returns {Map<string, Span[]>}
 */
export function spans(ranges) {
  /** @type {Map<string, Span[]>} */
  const found = new Map();
  for (const range of ranges) {
    for (const { decision } of range.decisions) {
      const runs = found.get(decision) ?? [];
      const last = runs[runs.length - 1];
      if (last && last.last + 1 === range.first_line) last.last = range.last_line;
      else runs.push({ first: range.first_line, last: range.last_line });
      found.set(decision, runs);
    }
  }
  return found;
}

/**
 * The lane of each rail, the lowest free along its lines.
 * @template {Span} R
 * @param {R[]} rails
 * @returns {Array<R & { lane: number }>}
 */
export function lanes(rails) {
  const sorted = [...rails].sort((a, b) => a.first - b.first || (b.last - b.first) - (a.last - a.first));
  /** @type {number[]} */
  const ends = [];
  return sorted.map((rail) => {
    let lane = ends.findIndex((end) => end < rail.first);
    if (lane < 0) lane = ends.length;
    ends[lane] = rail.last;
    return { ...rail, lane };
  });
}

/**
 * The top of each note, each wanting `top` and `height` tall, in the
 * order given, which is by line: a note meeting the one above slides
 * under it, `gap` apart.
 * @param {Array<{ top: number, height: number }>} notes
 * @param {number} gap
 * @returns {number[]}
 */
export function pinned(notes, gap) {
  let floor = -Infinity;
  return notes.map(({ top, height }) => {
    const at = Math.max(top, floor);
    floor = at + height + gap;
    return at;
  });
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
