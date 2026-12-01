// The target of a route's request: its path and its query, each key the
// argument's name and each value its text percent-encoded, as the server
// parses a query into the command's arguments.

/** @import { Routes } from '../types/routes.js' */

/**
 * The target `path` is asked at with `query`: its arguments by name, one
 * absent left out, in the order of their names so one query is one
 * target.
 * @template {keyof Routes} P
 * @param {P} path
 * @param {Routes[P]['query']} query
 * @returns {string}
 */
export function target(path, query) {
  const given = Object.entries(query)
    .filter(([, value]) => value !== undefined)
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(String(value))}`);
  return given.length === 0 ? path : `${path}?${given.join('&')}`;
}
