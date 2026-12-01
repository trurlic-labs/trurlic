// An address of the code tree: a node's path from the code root, `.` for
// the code root, the grammar of an anchor's path, its segments joined by
// `/`, none empty, `.` or `..`. Where a node stands in the tree is read
// from its address here and nowhere else.

/** The address of the code root. */
export const ROOT = '.';

/**
 * The addresses from the top level down to the node at `address`, each
 * holding the next, its own last; none for the code root.
 * @param {string} address
 * @returns {string[]}
 */
export function chainOf(address) {
  if (address === ROOT) return [];
  const segments = address.split('/');
  return segments.map((_, at) => segments.slice(0, at + 1).join('/'));
}

/**
 * The name of the node at `address`: its path's last segment, `.` for
 * the code root.
 * @param {string} address
 * @returns {string}
 */
export function nameOf(address) {
  return address.slice(address.lastIndexOf('/') + 1);
}
