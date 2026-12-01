// Where a file's rails and notes go: placing alone. A decision's spans are
// the runs of the frame's ranges that list it; each span is a rail in the
// gutter, in the lowest lane free along it, rails taken by their first
// line and the longest first, so nesting reads as brackets. A note wants
// the top of its line and slides under the note above where they meet.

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
