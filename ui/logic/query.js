// The target of a route's request: its path and its query, each key the
// argument's name and each value its text percent-encoded, as the server
// parses a query into the command's arguments; and what a request ends in
// when it gives no result.

/** @import { Routes } from '../types/routes.js' */

/** A command's refusal, as its JSON names it. @typedef {{ kind: string, message: string }} Refusal */

/**
 * An answer that is no result: a refusal, or a failure, `curable` when a
 * later answer may cure it.
 * @typedef {{ kind: 'refusal', refusal: Refusal } | { kind: 'failure', message: string, curable: boolean }} Stop
 */

/**
 * The target `path` is asked at with `query`: its arguments by name, one
 * absent left out, an array as one pair an item in its order, in the
 * order of their names so one query is one target.
 * @template {keyof Routes} P
 * @param {P} path
 * @param {Routes[P]['query']} query
 * @returns {string}
 */
export function target(path, query) {
  const given = Object.entries(query)
    .filter(([, value]) => value !== undefined)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .flatMap(([key, value]) => (Array.isArray(value) ? value : [value])
      .map((item) => `${encodeURIComponent(key)}=${encodeURIComponent(String(item))}`));
  return given.length === 0 ? path : `${path}?${given.join('&')}`;
}
