// The owner's marks: an answer chosen on the page and not yet sent, each
// to one decision, by the key of the text the page read. A decision holds
// one mark, the last chosen, and the marks are in the order they were
// last chosen, so the last can be taken back. What is sent is the marks
// as the answers' route takes them; what comes back unanswered as
// changed is each mark the route refused for it, with the choice the
// owner marked, so its text can be read against the text now. Marks kept
// across a reload are read back from their JSON, an entry that is no mark
// left out; a mark whose decision and key the queue no longer holds is
// dropped, and a send drops the marks it sent alone.

/** @import { AcceptQuery, AcceptResult } from '../types/routes.js' */

/**
 * An answer chosen: take the choice, reject, or prefer the alternative
 * `option`, counted from 1.
 * @typedef {{ answer: 'accept' } | { answer: 'reject' } | { answer: 'prefer', option: number }} Mark
 */

/**
 * A mark on the decision `name`, whose text the page read under `key`
 * with `choice` its choice.
 * @typedef {{ name: string, key: string, choice: string, mark: Mark }} Marked
 */

/** A key as the page reads it: 32 lowercase hexadecimal digits. */
const KEY = /^[0-9a-f]{32}$/;

/**
 * The marks `text` holds, the JSON of a list of them: none for text that
 * is none or no list, and no entry that is not a mark, a decision named
 * twice kept once, its last.
 * @param {string | null} text
 * @returns {Marked[]}
 */
export function restored(text) {
  /** @type {unknown} */
  let value;
  try {
    value = JSON.parse(text ?? '[]');
  } catch {
    return [];
  }
  if (!Array.isArray(value)) return [];
  return value.map(markedOf).reduce((marks, entry) => (entry === null ? marks : marking(marks, entry)), /** @type {Marked[]} */ ([]));
}

/**
 * The mark `value` is, or `null` when it is none.
 * @param {unknown} value
 * @returns {Marked | null}
 */
function markedOf(value) {
  if (typeof value !== 'object' || value === null) return null;
  const { name, key, choice, mark } = /** @type {{ [key: string]: unknown }} */ (value);
  if (typeof name !== 'string' || typeof key !== 'string' || !KEY.test(key) || typeof choice !== 'string') return null;
  if (typeof mark !== 'object' || mark === null) return null;
  const { answer, option } = /** @type {{ [key: string]: unknown }} */ (mark);
  if (answer === 'accept' || answer === 'reject') return { name, key, choice, mark: { answer } };
  if (answer === 'prefer' && typeof option === 'number' && Number.isInteger(option) && option > 0) {
    return { name, key, choice, mark: { answer, option } };
  }
  return null;
}

/**
 * `marks` with `entry` the mark of its decision, chosen last.
 * @param {Marked[]} marks
 * @param {Marked} entry
 * @returns {Marked[]}
 */
export function marking(marks, entry) {
  return [...marks.filter((marked) => marked.name !== entry.name), entry];
}

/**
 * `marks` without the mark of `name`.
 * @param {Marked[]} marks
 * @param {string} name
 * @returns {Marked[]}
 */
export function unmarking(marks, name) {
  return marks.filter((marked) => marked.name !== name);
}

/**
 * `marks` less each whose decision and key `items`, the whole queue, do
 * not hold: a mark to a decision gone, answered or changed since it was
 * marked, which the page draws nowhere.
 * @param {Marked[]} marks
 * @param {Array<{ decision: string, key: string }>} items
 * @returns {Marked[]}
 */
export function queued(marks, items) {
  const held = new Set(items.map((item) => `${item.decision}\n${item.key}`));
  return marks.filter((marked) => held.has(`${marked.name}\n${marked.key}`));
}

/**
 * `marks` less those `sent` held when it was sent: a mark chosen while
 * the send waited, a new one or one in place of a mark sent, stays.
 * @param {Marked[]} marks
 * @param {Marked[]} sent
 * @returns {Marked[]}
 */
export function unsent(marks, sent) {
  const gone = new Set(sent);
  return marks.filter((marked) => !gone.has(marked));
}

/**
 * The answers `marks` send, in the order they were chosen.
 * @param {Marked[]} marks
 * @returns {AcceptQuery}
 */
export function answers(marks) {
  return {
    answers: marks.map(({ name, key, mark }) => (mark.answer === 'prefer'
      ? { name, key, answer: 'prefer', option: mark.option }
      : { name, key, answer: mark.answer })),
  };
}

/**
 * The marks sent that `result` refused as changed since the page read
 * them, in its order, each with the choice the owner marked.
 * @param {Marked[]} sent
 * @param {AcceptResult} result
 * @returns {Array<{ name: string, choice: string }>}
 */
export function changed(sent, result) {
  const choices = new Map(sent.map((marked) => [marked.name, marked.choice]));
  return result.refused.flatMap((refused) => {
    const choice = refused.kind === 'changed' ? choices.get(refused.decision) : undefined;
    return choice === undefined ? [] : [{ name: refused.decision, choice }];
  });
}
