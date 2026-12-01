// The word diff of two texts a command gives, the accepted and the
// proposed: the words the proposal keeps, adds and drops, by the longest
// common run of words. The page marks them and states no count of them.

import { h } from './dom.js';

/** The most cells of the table one diff fills: past it, the old text is dropped and the new added whole. */
export const MAX_CELLS = 250_000;

/** @typedef {{ op: 'same' | 'ins' | 'del', text: string }} Part */

/**
 * The words of `text`, in order: its runs of characters between spaces.
 * @param {string} text
 * @returns {string[]}
 */
function words(text) {
  return text.match(/[^\s]+/g) ?? [];
}

/**
 * The parts that turn `before` into `after`, word by word, words parted
 * by one space: each run the same in both, and between two such runs
 * the words dropped, then the words added.
 * @param {string} before
 * @param {string} after
 * @returns {Part[]}
 */
export function diff(before, after) {
  const a = words(before);
  const b = words(after);
  if (a.length * b.length > MAX_CELLS) return joined([...a.map(del), ...b.map(ins)]);
  // run(i, j): the longest common run of a[i..] and b[j..], 0 past either end.
  const width = b.length + 1;
  const longest = new Uint32Array((a.length + 1) * width);
  const run = (/** @type {number} */ i, /** @type {number} */ j) => longest[i * width + j] ?? 0;
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      longest[i * width + j] = a[i] === b[j] ? run(i + 1, j + 1) + 1 : Math.max(run(i + 1, j), run(i, j + 1));
    }
  }
  /** @type {Part[]} */
  const parts = [];
  let i = 0;
  let j = 0;
  for (let word = a[i], other = b[j]; word !== undefined && other !== undefined; word = a[i], other = b[j]) {
    if (word === other) {
      parts.push({ op: 'same', text: word });
      i += 1;
      j += 1;
    } else if (run(i + 1, j) >= run(i, j + 1)) {
      parts.push(del(word));
      i += 1;
    } else {
      parts.push(ins(other));
      j += 1;
    }
  }
  return joined([...parts, ...a.slice(i).map(del), ...b.slice(j).map(ins)]);
}

/** @param {string} text @returns {Part} */
function del(text) {
  return { op: 'del', text };
}

/** @param {string} text @returns {Part} */
function ins(text) {
  return { op: 'ins', text };
}

/**
 * `parts`, one a word, as runs: the words of a run the same joined, and
 * between two of them the dropped words before the added ones.
 * @param {Part[]} parts
 * @returns {Part[]}
 */
function joined(parts) {
  /** @type {Part[]} */
  const out = [];
  /** @type {{ del: string[], ins: string[] }} */
  let changed = { del: [], ins: [] };
  const flush = () => {
    if (changed.del.length > 0) out.push(del(changed.del.join(' ')));
    if (changed.ins.length > 0) out.push(ins(changed.ins.join(' ')));
    changed = { del: [], ins: [] };
  };
  for (const part of parts) {
    if (part.op === 'same') {
      flush();
      const last = out[out.length - 1];
      if (last && last.op === 'same') last.text += ` ${part.text}`;
      else out.push({ ...part });
    } else {
      changed[part.op].push(part.text);
    }
  }
  flush();
  return out;
}

/**
 * `after` with the words it adds and the words of `before` it drops
 * marked: `<ins>` and `<del>`, each holding its text as text, a space
 * between two runs.
 * @param {string} before
 * @param {string} after
 * @returns {Array<Node | string>}
 */
export function marked(before, after) {
  return diff(before, after).flatMap((part, at) => {
    const run = part.op === 'same' ? part.text : h(part.op, {}, part.text);
    return at === 0 ? [run] : [' ', run];
  });
}
