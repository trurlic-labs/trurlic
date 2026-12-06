// What a node's readout says the index did not read of the files the walk
// reaches at or below it, each count as the level gives it.

/** @import { Child } from './names.js' */

/**
 * The notes of what the index did not read below `child`: the files
 * whose imports it does not read, then the files none of whose bytes it
 * read, each where there is one. Empty only where it read every file
 * and every file's imports, the one node the readout may say uses
 * nothing.
 * @param {Child} child
 * @returns {string[]}
 */
export function unread(child) {
  const { imports, lines } = child;
  /** @param {number} count */
  const files = (count) => (count === 1 ? '1 file' : `${count} files`);
  return [
    imports && imports.unread_files > 0 ? `imports of ${files(imports.unread_files)} not read` : null,
    lines && lines.unread_files > 0 ? `${files(lines.unread_files)} not read` : null,
  ].filter((note) => note !== null);
}
