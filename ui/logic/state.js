// The state a decision or a node is drawn in. A command says each fact a
// state stands for: whether it is broken, its status, whether it asks
// first and whether it is a revision. It says too how many of its anchors,
// and of the entries of the rule that binds it, do not resolve. This file takes the
// first of them in the design's fixed order, broken, does not resolve,
// ask first, revised, proposed, then accepted, and computes none.

/**
 * A state, also the one class that sets its colours in page.css.
 * @typedef {'broken' | 'unres' | 'ask' | 'rev' | 'prop' | 'acc'} State
 */

/**
 * The state `decision` is drawn in. A broken rule, and an anchor or an
 * entry of the rule that binds it that does not resolve, are drawn
 * whatever the status; asking first and a revision only on a proposal,
 * which waits for the owner.
 * @param {{ status: 'proposed' | 'accepted', asks_first: boolean, revised: boolean, broken: boolean, anchors_not_resolving: number, entries_not_resolving: number }} decision
 * @returns {State}
 */
export function stateOf(decision) {
  if (decision.broken) return 'broken';
  if (decision.anchors_not_resolving > 0 || decision.entries_not_resolving > 0) return 'unres';
  switch (decision.status) {
    case 'accepted': return 'acc';
    case 'proposed': return decision.asks_first ? 'ask' : decision.revised ? 'rev' : 'prop';
    default: return exhausted(decision.status);
  }
}

/**
 * What no value reaches: a value a later schema adds fails the type check
 * where it must be handled.
 * @param {never} value
 * @returns {never}
 */
export function exhausted(value) {
  throw new Error(`no case for ${String(value)}`);
}

/**
 * What a command counts of the decisions in a node.
 * @typedef {{ broken: number, proposed: number, asks_first: number, revised: number, decisions_not_resolving: number }} Counts
 */

/**
 * Each state a node's counts count, with its count, in the design's order.
 * @param {Counts} counts
 * @returns {Array<[State, number]>}
 */
export function waiting(counts) {
  return [['broken', counts.broken], ['unres', counts.decisions_not_resolving], ['ask', counts.asks_first], ['rev', counts.revised], ['prop', counts.proposed]];
}

/**
 * The state a node's counts draw, with its count: the first state whose
 * count the command gives above zero; `null` when nothing waits.
 * @param {Counts} counts
 * @returns {{ state: State, count: number } | null}
 */
export function signalOf(counts) {
  const first = waiting(counts).find(([, count]) => count > 0);
  return first ? { state: first[0], count: first[1] } : null;
}
