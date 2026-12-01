// Asking the server. Every answer is one of three: a command's result
// (200), a command's refusal (422, `{"error": {"kind", "message"}}`), or
// a failure: the one line of text the server writes for any other status,
// the network's error, or a body cut off or not JSON. At most
// `MAX_IN_FLIGHT` requests are in flight at once, under the server's eight
// connections. A result is kept until the change stamp moves, `forget`
// dropping them, and one asked before the stamp moved is not kept after;
// `check`'s, whole or of one decision, which a place reads again each time
// it opens, and the stamp's own are never kept. A failure says whether a later answer may cure it:
// no server, or every connection of the server taken (503).

/** @import { Routes } from './types/routes.js' */

import { exhausted } from './logic/state.js';
import { target } from './logic/query.js';

/** The requests in flight at once: the stamp's poll, a place's reads and a file's window together stay under the server's eight connections. */
const MAX_IN_FLIGHT = 4;

/** The routes whose results are never kept. */
const UNKEPT = new Set(['/api/check', '/api/check/decision', '/api/stamp']);

/** A command's refusal, as its JSON names it. @typedef {{ kind: string, message: string }} Refusal */

/**
 * An answer that is no result: a refusal, or a failure, `curable` when a
 * later answer may cure it.
 * @typedef {{ kind: 'refusal', refusal: Refusal } | { kind: 'failure', message: string, curable: boolean }} Stop
 */

/**
 * An answer of `P`.
 * @template {keyof Routes} P
 * @typedef {{ kind: 'result', result: Routes[P]['result'] } | Stop} Answer
 */

/** Each result kept, by the target it answered. @type {Map<string, unknown>} */
const kept = new Map();

/** How many times the stamp moved: a result asked before it last moved is not kept. */
let generation = 0;

let inFlight = 0;
/** @type {Array<() => void>} */
const waiting = [];

/** Wait for a slot of the `MAX_IN_FLIGHT`. @returns {Promise<void>} */
function slot() {
  if (inFlight < MAX_IN_FLIGHT) {
    inFlight += 1;
    return Promise.resolve();
  }
  return new Promise((resolve) => { waiting.push(resolve); });
}

/** Hand the slot to the next request waiting, or free it. */
function release() {
  const next = waiting.shift();
  if (next) next();
  else inFlight -= 1;
}

/** Drop every result kept: the stamp moved. */
export function forget() {
  kept.clear();
  generation += 1;
}

/**
 * The stamp a page holds: the last one the server gave, `null` while the
 * server refuses it, as with no graph yet, `undefined` before any answer.
 * @typedef {string | null | undefined} Held
 */

/**
 * What the stamp's `answer` makes of the stamp `held`, and whether that
 * is a move: a stamp other than the one held, a graph come where the
 * server refused one, or one gone. A failure of the server moves nothing.
 * @param {Held} held
 * @param {Answer<'/api/stamp'>} answer
 * @returns {{ held: Held, moved: boolean }}
 */
export function stampAfter(held, answer) {
  switch (answer.kind) {
    case 'result': return { held: answer.result.stamp, moved: held !== undefined && held !== answer.result.stamp };
    case 'refusal': return { held: null, moved: typeof held === 'string' };
    case 'failure': return { held, moved: false };
    default: return exhausted(answer);
  }
}

/**
 * The answer of `path` for `query`; never a throw, a body that does not
 * arrive whole or is not JSON being a failure.
 * @template {keyof Routes} P
 * @param {P} path
 * @param {Routes[P]['query']} query
 * @returns {Promise<Answer<P>>}
 */
export async function ask(path, query) {
  const at = target(path, query);
  if (kept.has(at)) {
    // A result is kept under the target that names its route, so it is that route's.
    const result = /** @type {Routes[P]['result']} */ (kept.get(at));
    return { kind: 'result', result };
  }
  const born = generation;
  await slot();
  const answer = await fetched(path, at).finally(release);
  if (answer.kind === 'result' && !UNKEPT.has(path) && born === generation) kept.set(at, answer.result);
  return answer;
}

/**
 * The answer the server gives at `at`, a target of `path`.
 * @template {keyof Routes} P
 * @param {P} path
 * @param {string} at
 * @returns {Promise<Answer<P>>}
 */
async function fetched(path, at) {
  /** @type {Response} */
  let response;
  try {
    response = await fetch(at, { headers: { Accept: 'application/json' } });
  } catch {
    return { kind: 'failure', message: 'The server does not answer: is `trurlic ui` still running?', curable: true };
  }
  /** @type {string} */
  let text;
  try {
    text = await response.text();
  } catch {
    return { kind: 'failure', message: `${response.status} for ${path} was cut off`, curable: false };
  }
  if (response.status !== 200 && response.status !== 422) return { kind: 'failure', message: `${response.status}: ${text}`, curable: response.status === 503 };
  /** @type {unknown} */
  let body;
  try {
    body = JSON.parse(text);
  } catch {
    return { kind: 'failure', message: `${response.status} for ${path} is not JSON`, curable: false };
  }
  // The server answers 200 with the route's result and 422 with a refusal, as the schemas it pins state.
  if (response.status === 200) return { kind: 'result', result: /** @type {Routes[P]['result']} */ (body) };
  return { kind: 'refusal', refusal: /** @type {{ error: Refusal }} */ (body).error };
}
