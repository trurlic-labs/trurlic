// A file's lines as they come, a window at a time, and their colours. A
// line is coloured from what the line before it leaves open, a block
// comment or a string; until that is known, the line is plain, as is every
// line after one a window cut, whose end no window shows. A window
// that comes colours its lines and the lines after it, while what each
// leaves open differs from what it left before, so a window above one
// already shown corrects it and stops where nothing changes. Which line a
// window is asked from is here too: arithmetic alone, no request.

/** @import { Language, Open, Token } from './lex.js' */

import { tokenize } from './lex.js';

/** What one line shows: its text, its tokens when known, the bytes a window cut from it. @typedef {{ text: string, tokens: Token[] | null, cut: number | null }} Shown */

/**
 * Whether `a` and `b` leave the same run open.
 * @param {Open} a
 * @param {Open} b
 * @returns {boolean}
 */
function sameOpen(a, b) {
  if (a === null || b === null) return a === b;
  return a.end === b.end && a.cls === b.cls && a.escape === b.escape;
}

export class Lines {
  /** @type {Array<string | undefined>} */
  texts;
  /** @type {Array<Token[] | undefined>} */
  tokens;
  /** What each line leaves open; `undefined` while not known. @type {Array<Open | undefined>} */
  open;
  /** The bytes a window cut from a line, by the line's position. @type {Map<number, number>} */
  cut = new Map();

  /**
   * @param {number} count the file's lines
   * @param {Language | null} language `null` for plain text
   */
  constructor(count, language) {
    this.count = count;
    this.language = language;
    this.texts = new Array(count);
    this.tokens = new Array(count);
    this.open = new Array(count);
  }

  /**
   * Take the lines of a window from position `first`, the first of them
   * cut by `cut` bytes when the window says so, and colour them and the
   * lines after them while what they leave open changes.
   * @param {number} first
   * @param {string[]} lines
   * @param {number | undefined} cut
   */
  take(first, lines, cut) {
    lines.forEach((text, offset) => { this.texts[first + offset] = text; });
    if (cut !== undefined) this.cut.set(first, cut);
    this.colour(first);
  }

  /**
   * Colour from position `from` on, each line from what the line before
   * leaves open; stop at a line with no text, at one whose open run is
   * not known before it, after one that leaves open what it did, and
   * after a cut one, what whose missing end leaves open being unknown.
   * @param {number} from
   */
  colour(from) {
    for (let at = from; at < this.count; at += 1) {
      const text = this.texts[at];
      if (text === undefined) return;
      const before = at === 0 ? null : this.open[at - 1];
      if (before === undefined) return;
      if (this.language === null) {
        this.tokens[at] = [[null, text]];
        this.open[at] = null;
        continue;
      }
      const lexed = tokenize(this.language, text, before);
      this.tokens[at] = lexed.tokens;
      if (this.cut.has(at)) return;
      const was = this.open[at];
      this.open[at] = lexed.open;
      if (was !== undefined && sameOpen(was, lexed.open)) return;
    }
  }

  /**
   * What the line at position `at` shows; `null` before its window came.
   * @param {number} at
   * @returns {Shown | null}
   */
  shown(at) {
    const text = this.texts[at];
    if (text === undefined) return null;
    return { text, tokens: this.tokens[at] ?? null, cut: this.cut.get(at) ?? null };
  }

  /**
   * The first position from `from` to `to`, `to` left out, with no text.
   * @param {number} from
   * @param {number} to
   * @returns {number | undefined}
   */
  missing(from, to) {
    for (let at = Math.max(0, from); at < Math.min(to, this.count); at += 1) {
      if (this.texts[at] === undefined) return at;
    }
    return undefined;
  }

  /**
   * Where to ask a window from to fill the lines `first` to `last`, `last`
   * left out, a window being `windowLength` lines: from the first missing
   * line, or a window's length above the first line that came after it
   * when that is earlier, so the hole a scroll up opens takes one window.
   * `undefined` when none is missing.
   * @param {number} first
   * @param {number} last
   * @param {number} windowLength `0` before any window came
   * @returns {number | undefined}
   */
  askFrom(first, last, windowLength) {
    const hole = this.missing(first, last);
    if (hole === undefined) return undefined;
    let after = hole;
    while (after < this.count && this.texts[after] === undefined) after += 1;
    if (after === this.count || windowLength === 0) return hole;
    return Math.max(0, Math.min(hole, after - windowLength));
  }
}

/**
 * The line a step through the notes goes to from the line `top` shows at
 * the top: the first note's line below it, `way` 1, or the last above it,
 * `way` -1; `undefined` when none is.
 * @param {number[]} lines the notes' lines, in order
 * @param {number} top
 * @param {1 | -1} way
 * @returns {number | undefined}
 */
export function step(lines, top, way) {
  if (way > 0) return lines.find((line) => line > top);
  return lines.findLast((line) => line < top);
}
