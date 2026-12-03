// The reads a place shows whole: each page of a paged result asked after
// the one before, from where the command says the next starts, so a read
// holds one request in flight. A page that names a page this read asked
// already stops the read as a failure: a command that named itself, or a
// write between two pages that reordered a cursor into a cycle, would be
// asked forever. The queue and the code tree's levels are read so by more
// than one place, the decisions that hold a rule by one.

/** @import { Routes, StatusQuery, StatusResult, MapQuery, MapResult } from './types/routes.js' */
/** @import { Stop } from './logic/query.js' */
/** @import { Child } from './logic/names.js' */

import { ask } from './api.js';
import { target } from './logic/query.js';

/**
 * Every page of `P`, the first of them always there, or the first refusal
 * or failure.
 * @template {keyof Routes} P
 * @typedef {{ kind: 'result', results: [Routes[P]['result'], ...Array<Routes[P]['result']>] } | Stop} Pages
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
  const first = await ask(path, query);
  if (first.kind !== 'result') return first;
  /** @type {[Routes[P]['result'], ...Array<Routes[P]['result']>]} */
  const results = [first.result];
  const seen = new Set([target(path, query)]);
  for (let asked = query, next = after(query, first.result); next !== null;) {
    const page = target(path, next);
    if (seen.has(page)) {
      return { kind: 'failure', message: `${target(path, asked)} names ${page}, a page this read asked already`, curable: false };
    }
    seen.add(page);
    asked = next;
    const answer = await ask(path, asked);
    if (answer.kind !== 'result') return answer;
    results.push(answer.result);
    next = after(asked, answer.result);
  }
  return { kind: 'result', results };
}

/** @typedef {NonNullable<StatusResult['queue']>['items'][number]} QueueItem */
/** @typedef {NonNullable<StatusResult['rules']>['items'][number]} RulesItem */

/**
 * The queue, every page, and its items in its order.
 * @returns {Promise<{ kind: 'result', results: [StatusResult, ...StatusResult[]], items: QueueItem[] } | Stop>}
 */
export async function readQueue() {
  const read = await readAll('/api/status', { section: 'queue' }, afterQueue);
  if (read.kind !== 'result') return read;
  return { ...read, items: read.results.flatMap((page) => page.queue?.items ?? []) };
}

/**
 * The children of the node at `node`, the top for `null`, every page.
 * @param {string | null} node
 * @returns {Promise<{ kind: 'result', results: [MapResult, ...MapResult[]], children: Child[] } | Stop>}
 */
export async function readLevel(node) {
  const read = await readAll('/api/map', node === null ? {} : { node }, afterLevel);
  if (read.kind !== 'result') return read;
  return { ...read, children: read.results.flatMap((page) => page.children) };
}

/**
 * The levels the tree shows beside a node whose chain's holders are
 * `holders`: the top's, then each holder's, or the answer that is no
 * result.
 * @param {string[]} holders
 * @returns {Promise<Array<Child[] | Stop>>}
 */
export async function readLevels(holders) {
  const reads = await Promise.all([null, ...holders].map(readLevel));
  return reads.map((read) => (read.kind === 'result' ? read.children : read));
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
 * The query of the rules section's page after `result`.
 * @param {StatusQuery} query
 * @param {StatusResult} result
 * @returns {StatusQuery | null}
 */
export function afterRules(query, result) {
  const next = result.counts.rules?.next;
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
