// The runs of a list in the order a command gives it: each stretch of
// consecutive items that share a key. A run groups and never orders, so
// a key that comes again after another starts a run of its own.

/**
 * The runs of `items` by `key`, in their order.
 * @template T, K
 * @param {T[]} items
 * @param {(item: T) => K} key
 * @returns {Array<{ key: K, items: T[] }>}
 */
export function runs(items, key) {
  /** @type {Array<{ key: K, items: T[] }>} */
  const found = [];
  for (const item of items) {
    const own = key(item);
    const last = found.at(-1);
    if (last !== undefined && last.key === own) last.items.push(item);
    else found.push({ key: own, items: [item] });
  }
  return found;
}
