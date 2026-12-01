// Reading a paged result to its end, where a place shows all of it: each
// page asked after the one before, from where the command says the next
// starts, so a reader holds one request in flight. A page that names a
// page this read asked already stops the read as a failure: a command that
// named itself, or a write between two pages that reordered a cursor into
// a cycle, would be asked forever.

/** @import { Routes, StatusQuery, StatusResult, MapQuery, MapResult } from './types/routes.js' */
/** @import { Stop } from './api.js' */

import { ask } from './api.js';
import { target } from './logic/query.js';

/**
 * Every page of `P`, or the first refusal or failure.
 * @template {keyof Routes} P
 * @typedef {{ kind: 'result', results: Array<Routes[P]['result']> } | Stop} Pages
 */

/**
 * Every page of `path` from `query` on, `after` giving the query of the
 * page after a result, `null` after the last.
 * @template {keyof Routes} P
 * @param {P} path
 * @param {Routes[P]['query']} query
 * @param {(query: Routes[P]['query'], result: Routes[P]['result']) => Routes[P]['query'] | null} after
 * @returns {Promise<Pages<P>>}
 */
export async function readAll(path, query, after) {
  /** @type {Array<Routes[P]['result']>} */
  const results = [];
  const seen = new Set([target(path, query)]);
  for (let asked = query; ;) {
    const answer = await ask(path, asked);
    if (answer.kind !== 'result') return answer;
    results.push(answer.result);
    const next = after(asked, answer.result);
    if (next === null) return { kind: 'result', results };
    const page = target(path, next);
    if (seen.has(page)) {
      return { kind: 'failure', message: `${target(path, asked)} names ${page}, a page this read asked already`, curable: false };
    }
    seen.add(page);
    asked = next;
  }
}

/**
 * The query of the queue's page after `result`.
 * @param {StatusQuery} query
 * @param {StatusResult} result
 * @returns {StatusQuery | null}
 */
export function afterQueue(query, result) {
  const next = result.counts.queue?.next;
  return next === undefined ? null : { ...query, from: next };
}

/**
 * The query of a level's page after `result`.
 * @param {MapQuery} query
 * @param {MapResult} result
 * @returns {MapQuery | null}
 */
export function afterLevel(query, result) {
  return result.next === undefined ? null : { ...query, from: result.next };
}

/**
 * The query of the page after `result` of a result paged by position:
 * `check`'s, a node's decisions, a frame.
 * @template {{ from_position?: number }} Q
 * @param {Q} query
 * @param {{ next?: number }} result
 * @returns {Q | null}
 */
export function afterPosition(query, result) {
  return result.next === undefined ? null : { ...query, from_position: result.next };
}
