// A file's lines as rows: every line its own row, or, with its changes
// only, the lines a change wrote with `CONTEXT` lines around each, every
// other stretch folded into one row. A row's place is its number, as a
// line's is in `margin.js`; this file maps a line to its row and back,
// and marks the lines of the change: arithmetic alone, no request.

/** The lines kept around a change when the rest is folded. */
export const CONTEXT = 3;

/** A run of lines, from `start`, counted from 1. @typedef {{ start: number, count: number }} Run */

/**
 * A row: the line `line`, or the fold of the lines `first` to `last`.
 * @typedef {{ line: number } | { first: number, last: number }} Row
 */

/** The rows of a file. */
export class Rows {
  /**
   * The rows of a file of `count` lines: one a line, or, where `hunks` is
   * given, the lines of each hunk and `CONTEXT` around it, the stretches
   * between them folded. A hunk that takes lines out holds none, and keeps
   * the lines around the place it took them from.
   * @param {number} count
   * @param {Run[] | null} hunks
   */
  constructor(count, hunks) {
    /** @type {Row[] | null} the rows, `null` while every line is its own */
    this.rows = null;
    /** @type {number[]} each line's row, from line 1 at position 0, when folded */
    this.at = [];
    this.count = count;
    if (hunks === null) return;
    const kept = new Array(count + 2).fill(false);
    for (const hunk of hunks) {
      const first = Math.max(1, hunk.start - CONTEXT);
      const last = Math.min(count, hunk.start + Math.max(hunk.count, 1) - 1 + CONTEXT);
      for (let line = first; line <= last; line += 1) kept[line] = true;
    }
    /** @type {Row[]} */
    const rows = [];
    for (let line = 1; line <= count; line += 1) {
      if (kept[line]) {
        rows.push({ line });
      } else {
        const previous = rows[rows.length - 1];
        if (previous && 'first' in previous && previous.last === line - 1) previous.last = line;
        else rows.push({ first: line, last: line });
      }
      this.at.push(rows.length - 1);
    }
    this.rows = rows;
  }

  /** How many rows there are. @returns {number} */
  get length() {
    return this.rows === null ? this.count : this.rows.length;
  }

  /**
   * The row at position `at`.
   * @param {number} at
   * @returns {Row}
   */
  row(at) {
    return this.rows === null ? { line: at + 1 } : (this.rows[at] ?? { line: at + 1 });
  }

  /**
   * The position of the row holding line `line`, counted from 1: its own,
   * or the fold's.
   * @param {number} line
   * @returns {number}
   */
  of(line) {
    if (this.rows === null) return line - 1;
    return this.at[Math.min(Math.max(line, 1), this.count) - 1] ?? 0;
  }

  /**
   * The first line of the row at position `at`.
   * @param {number} at
   * @returns {number}
   */
  firstLine(at) {
    const row = this.row(at);
    return 'line' in row ? row.line : row.first;
  }
}

/**
 * The lines `hunks` wrote, and those of them in a run of `uncovered`.
 * @param {Array<Run & { uncovered: Run[] }>} hunks
 * @returns {{ written: Set<number>, uncovered: Set<number> }}
 */
export function changedLines(hunks) {
  /** @param {Run} run */
  const lines = (run) => Array.from({ length: run.count }, (_, at) => run.start + at);
  return {
    written: new Set(hunks.flatMap(lines)),
    uncovered: new Set(hunks.flatMap((hunk) => hunk.uncovered.flatMap(lines))),
  };
}
