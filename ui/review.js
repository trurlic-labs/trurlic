// Review: what waits for the owner. A band with the queue's total, a
// reading of each mark the queue carries and how many decisions of all
// the owner accepted; then the anchors `check` fails on, then the queue in
// its order, a decision in the section of the first mark it carries in
// that order, the rest by change. `check` is asked each time the place
// opens, as other worktrees are no part of the change stamp.

/** @import { StatusResult, CheckResult } from './types/routes.js' */
/** @import { View, Where } from './shell.js' */
/** @import { State } from './glyph.js' */

import { marked } from './diff.js';
import { h, promptBlock, visible } from './dom.js';
import { COUNTED, bareGlyph, glyph } from './glyph.js';
import { afterPosition, afterQueue, readAll } from './pages.js';
import { href } from './route.js';
import { cuts, stopped } from './shell.js';

/** @typedef {NonNullable<StatusResult['queue']>['items'][number]} Item */
/** @typedef {NonNullable<StatusResult['counts']['queue']>} QueueCounts */

/** What the band says of the anchors `check` fails on: anchors, not decisions. */
const FAILING = 'anchors fail check';

/**
 * The Review place.
 * @returns {Promise<View>}
 */
export async function review() {
  /** @type {Where} */
  const where = { tab: 'review', crumbs: [{ label: 'Review' }] };
  const [queue, check] = await Promise.all([
    readAll('/api/status', { section: 'queue' }, afterQueue),
    readAll('/api/check', {}, afterPosition),
  ]);
  if (queue.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(queue)), keys: [] };
  const [first] = queue.results;
  const counts = first?.counts;
  if (!first || !counts?.queue) return { where, node: h('div', { class: 'scroll' }), keys: [] };
  const items = queue.results.flatMap((page) => page.queue?.items ?? []);
  const failing = check.kind === 'result' ? check.results[0]?.counts.anchor_errors ?? 0 : 0;
  const node = h('div', { class: 'scroll', 'data-scroll': true },
    h('div', { class: 'home' },
      band(first.queue?.total ?? 0, counts.decisions, counts.queue, failing),
      cuts(queue.results),
      check.kind === 'result' ? anchorsFailing(check.results) : section('unres', [stopped(check)]),
      flagged(items.filter((item) => item.asks_first), 'ask'),
      flagged(items.filter((item) => item.revised && !item.asks_first), 'rev'),
      byChange(items.filter((item) => !item.asks_first && !item.revised))));
  return { where, node, keys: [['1', 'review'], ['2', 'system']] };
}

/**
 * The band: the count to answer, a reading of each mark present, and
 * how many decisions of all the owner accepted.
 * @param {number} total the queue's
 * @param {number} decisions
 * @param {QueueCounts} counts
 * @param {number} failing the anchors `check` fails on
 * @returns {HTMLElement}
 */
function band(total, decisions, counts, failing) {
  /** @type {Array<[State, number, string]>} */
  const present = [['unres', failing, FAILING], ['ask', counts.asks_first, COUNTED.ask], ['rev', counts.revised, COUNTED.rev]];
  const readings = present.filter(([, count]) => count > 0)
    .map(([state, count, word]) => h('li', { class: `bc s-${state}` }, bareGlyph(state), h('b', {}, String(count)), word));
  const fill = h('i', {});
  fill.style.width = `${decisions === 0 ? 0 : (100 * counts.accepted) / decisions}%`;
  const meter = h('span', { class: 'mt', role: 'img', 'aria-label': `${counts.accepted} of ${decisions} accepted` }, fill);
  return h('section', { class: 'hband', 'aria-label': 'What waits' },
    h('div', { class: 'hero' },
      h('p', { class: 'hh' }, h('span', { class: 'hn' }, String(total)), 'to answer'),
      readings.length > 0 ? h('ul', { class: 'hchips' }, readings) : null),
    h('div', { class: 'hread' },
      h('p', { class: 'ri' }, h('b', {}, String(counts.accepted)), h('span', {}, 'accepted by you'),
        h('em', {}, `of ${decisions}`), meter)));
}

/** Each section's head, which states no count. @type {Record<State, string>} */
const HEADS = {
  unres: 'Anchors that fail check',
  ask: 'Ask first',
  rev: 'Revisions',
  prop: 'Proposed, by change',
  acc: 'Accepted',
};

/**
 * A section headed in its state's colour.
 * @param {State} state
 * @param {Array<Node>} body
 * @returns {HTMLElement}
 */
function section(state, body) {
  return h('section', { class: `sec s-${state}` }, h('h2', { class: 'sh' }, HEADS[state]), body);
}

/**
 * The anchors `check` fails on, each with its finding and repair, and
 * the prompt that has an agent apply the repairs; nothing when none.
 * @param {CheckResult[]} pages
 * @returns {HTMLElement | null}
 */
function anchorsFailing(pages) {
  const failing = pages.flatMap((page) => page.anchors).filter((anchor) => anchor.severity === 'error');
  if (failing.length === 0) return null;
  const rows = failing.map((anchor) => h('a', { class: 'ql', href: href('decision', anchor.decision) },
    glyph('unres'),
    h('span', { class: 'tx' },
      h('span', { class: 'ch mono' }, visible(anchor.anchor)),
      h('span', { class: 'dl' }, h('b', {}, anchor.kind), anchor.cause,
        anchor.repair ? h('span', { class: 'rp' }, `repair: ${anchor.repair}`) : null)),
    h('span', { class: 'meta' }, h('span', { class: 'cp mono' }, visible(anchor.decision)))));
  const prompt = pages[0]?.repair_prompt;
  return section('unres', [h('div', { class: 'rows' }, rows), cuts(pages), prompt ? promptBlock('The repair, for an agent', prompt) : null]
    .filter((node) => node !== null));
}

/**
 * A row of the queue: its state, its choice, a revision's choice marked
 * against the accepted one, the revision mark where the row's state is
 * another, and what depends on it.
 * @param {Item} item
 * @param {State} state
 * @returns {HTMLElement}
 */
function row(item, state) {
  const choice = item.accepted_choice === undefined ? [item.choice] : marked(item.accepted_choice, item.choice);
  return h('a', { class: 'ql', href: href('decision', item.decision) },
    glyph(state),
    h('span', { class: 'tx' }, h('span', { class: 'ch' }, choice)),
    h('span', { class: 'meta' },
      item.revised && state !== 'rev' ? glyph('rev') : null,
      item.dependent_count > 0
        ? h('span', { class: 'deps', title: `${item.dependent_count} decisions depend on it` }, `\u2191${item.dependent_count}`)
        : null,
      h('span', { class: 'cp mono' }, visible(item.component))));
}

/**
 * The section of the queue's `items` under one mark; nothing when none.
 * @param {Item[]} items
 * @param {State} state
 * @returns {HTMLElement | null}
 */
function flagged(items, state) {
  if (items.length === 0) return null;
  return section(state, [h('div', { class: 'rows' }, items.map((item) => row(item, state)))]);
}

/**
 * The rest of the queue by the change that recorded it, each change in
 * the queue's order of its first decision.
 * @param {Item[]} items
 * @returns {HTMLElement | null}
 */
function byChange(items) {
  if (items.length === 0) return null;
  /** @type {Map<string | undefined, Item[]>} */
  const changes = new Map();
  for (const item of items) changes.set(item.origin, [...(changes.get(item.origin) ?? []), item]);
  const groups = [...changes].map(([origin, grouped]) => h('div', { class: 'chg' },
    h('h3', { class: 'chh' }, origin ?? h('i', {}, 'recorded under no change')),
    h('div', { class: 'rows' }, grouped.map((item) => row(item, 'prop')))));
  return section('prop', groups);
}
