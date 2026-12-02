// Review: what waits for the owner. A band with the proposed decisions, a
// reading of the graph's errors and the anchors and rule findings `check`
// fails on, of each mark the queue carries, and of how many decisions of
// all the owner accepted; then what `check` finds beyond anchors, each of its lists in
// its order, then the anchors it fails on, then the queue in its order, a
// decision in the section of the first mark it carries in that order, the
// rest by change. `check` is asked each time the place opens, as other
// worktrees are no part of the change stamp.

/** @import { StatusResult, CheckResult } from './types/routes.js' */
/** @import { View, Where } from './shell.js' */
/** @import { State } from './logic/state.js' */
/** @import { QueueItem as Item } from './pages.js' */

import { h, promptBlock } from './dom.js';
import { COUNTED, bareGlyph, findingOf, glyph, marked } from './glyph.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { about } from './logic/rules.js';
import { afterPosition, readAll, readQueue } from './pages.js';
import { cuts, stopped } from './shell.js';


/** What the band says of the anchors `check` fails on: anchors, not decisions. */
const FAILING = 'anchors fail check';

/** What the band says of the errors `check` fails on that are the graph's own. */
const GRAPH_FAILING = 'graph errors fail check';

/** What the band says of the rule findings `check` fails on: findings, not decisions. */
const RULES_FAILING = 'rule findings fail check';

/**
 * The Review place.
 * @returns {Promise<View>}
 */
export async function review() {
  /** @type {Where} */
  const where = { tab: 'review', crumbs: [{ label: 'Review' }] };
  const [queue, check] = await Promise.all([readQueue(), readAll('/api/check', {}, afterPosition)]);
  if (queue.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(queue)), keys: [] };
  const { counts } = queue.results[0];
  if (!counts.queue) throw new Error('status gave its queue section with no queue counts');
  const { items } = queue;
  const failing = check.kind === 'result' ? check.results[0].counts : null;
  const node = h('div', { class: 'scroll', 'data-scroll': true },
    h('div', { class: 'home' },
      band(counts.proposed, counts.decisions, counts.queue, failing),
      cuts(queue.results),
      check.kind === 'result' ? [cuts(check.results), beyondAnchors(check.results), anchorsFailing(check.results)] : section('unres', [stopped(check)]),
      flagged(items.filter((item) => item.asks_first), 'ask'),
      flagged(items.filter((item) => item.revised && !item.asks_first), 'rev'),
      byChange(items.filter((item) => !item.asks_first && !item.revised))));
  return { where, node, keys: [['1', 'review'], ['2', 'system']] };
}

/**
 * The band: the proposed decisions, a reading of the errors `check` fails
 * on and of each mark present, and how many decisions of all the owner
 * accepted.
 * @param {number} proposed
 * @param {number} decisions
 * @param {NonNullable<StatusResult['counts']['queue']>} counts
 * @param {CheckResult['counts'] | null} failing what `check` counts, `null` when it gave no result
 * @returns {HTMLElement}
 */
function band(proposed, decisions, counts, failing) {
  /** @type {Array<[State, number, string]>} */
  const present = [['unres', failing?.anchor_errors ?? 0, FAILING], ['ask', counts.asks_first, COUNTED.ask], ['rev', counts.revised, COUNTED.rev]];
  /** @type {Array<[number, string]>} */
  const errors = [[failing?.graph_errors ?? 0, GRAPH_FAILING], [failing?.rule_errors ?? 0, RULES_FAILING]];
  const readings = [
    ...errors.filter(([count]) => count > 0).map(([count, word]) => h('li', { class: 'bc' }, h('b', {}, String(count)), word)),
    ...present.filter(([, count]) => count > 0)
      .map(([state, count, word]) => h('li', { class: `bc ${state}` }, bareGlyph(state), h('b', {}, String(count)), word)),
  ];
  const fill = h('i', {});
  fill.style.width = `${decisions === 0 ? 0 : (100 * counts.accepted) / decisions}%`;
  const meter = h('span', { class: 'mt', 'aria-hidden': 'true' }, fill);
  return h('section', { class: 'hband', 'aria-label': 'What waits' },
    h('div', { class: 'hero' },
      h('p', { class: 'hh' }, h('span', { class: 'hn' }, String(proposed)), COUNTED.prop),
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
  return h('section', { class: `sec ${state}` }, h('h2', { class: 'sh' }, HEADS[state]), body);
}

/**
 * What `check` finds beyond anchors: each of its lists that holds an
 * item, under its key in the order of its schema, each item in the
 * command's order; nothing when every list is empty. No item is a link:
 * a file of the graph is no place of the page, and a rule's finding shows
 * its decision by name.
 * @param {[CheckResult, ...CheckResult[]]} pages
 * @returns {HTMLElement | null}
 */
function beyondAnchors(pages) {
  /** @param {CheckResult['issues'][number]} issue */
  const issueRow = (issue) => finding(issue.severity, said(issue.message), [issue.kind, visible(issue.subject)]);
  /** @type {Array<[string, HTMLElement[]]>} */
  const parts = [
    ['issues', pages.flatMap((page) => page.issues).map(issueRow)],
    ['placement_issues', pages.flatMap((page) => page.placement_issues).map(issueRow)],
    ['patterns', pages.flatMap((page) => page.patterns).map((pattern) => finding(pattern.severity, said(pattern.message), []))],
    ['history', pages.flatMap((page) => page.history).map((found) => finding(found.severity, said(found.message), [found.kind]))],
    ['non_canonical', pages.flatMap((page) => page.non_canonical)
      .map((file) => finding(file.severity, h('span', { class: 'ch mono' }, visible(file.file)), []))],
    ['rules', pages.flatMap((page) => page.rules)
      .map((rule) => finding(rule.finding.severity, h('span', { class: 'ch mono' }, visible(rule.decision)),
        [rule.finding.kind, rule.rule, ...about(rule.finding).map(visible)]))],
    ['unread_worktrees', pages.flatMap((page) => page.unread_worktrees)
      .map((unread) => finding(unread.severity, said(unread.cause), unread.worktree === undefined ? [] : [visible(unread.worktree)]))],
  ];
  const groups = parts.filter(([, rows]) => rows.length > 0)
    .map(([key, rows]) => h('div', { class: 'chg' }, h('h3', { class: 'chh' }, key), h('div', { class: 'rows' }, rows)));
  if (groups.length === 0) return null;
  return h('section', { class: 'sec' }, h('h2', { class: 'sh' }, 'Check, beyond anchors'), groups);
}

/**
 * A text the command gives, its line breaks kept and each line through
 * `visible`: a message holds the names and paths it is about.
 * @param {string} text
 * @returns {HTMLElement}
 */
function said(text) {
  return h('span', { class: 'ch msg' }, text.split('\n').map(visible).join('\n'));
}

/**
 * A row of what `check` finds beyond anchors: what it says, its kind and
 * what it is about beneath, and its severity at its end.
 * @param {string} severity
 * @param {HTMLElement} main
 * @param {string[]} beneath
 * @returns {HTMLElement}
 */
function finding(severity, main, beneath) {
  return h('div', { class: 'ql' },
    h('span', { class: 'tx' }, main, beneath.length > 0 ? h('span', { class: 'fd' }, beneath.map((text) => h('span', { class: 'mono' }, text))) : null),
    h('span', { class: 'meta' }, severity));
}

/**
 * The anchors `check` fails on, each with its finding and repair, and
 * the prompt that has an agent apply the repairs; nothing when none.
 * @param {[CheckResult, ...CheckResult[]]} pages
 * @returns {HTMLElement | null}
 */
function anchorsFailing(pages) {
  const failing = pages.flatMap((page) => page.anchors).filter((anchor) => anchor.finding.severity === 'error');
  if (failing.length === 0) return null;
  const rows = failing.map((anchor) => h('a', { class: 'ql', href: href({ place: 'decision', name: anchor.decision }) },
    glyph('unres'),
    h('span', { class: 'tx' }, h('span', { class: 'ch mono' }, visible(anchor.anchor)), findingOf(anchor.finding)),
    h('span', { class: 'meta' }, h('span', { class: 'cp mono' }, visible(anchor.decision)))));
  const prompt = pages[0].repair_prompt;
  return section('unres', [h('div', { class: 'rows' }, rows), prompt ? promptBlock('The repair, for an agent', prompt) : null]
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
  return h('a', { class: 'ql', href: href({ place: 'decision', name: item.decision }) },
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
 * The rest of the queue by the change that last wrote it, each change in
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
    h('h3', { class: 'chh' }, origin ?? h('i', {}, 'written under no change')),
    h('div', { class: 'rows' }, grouped.map((item) => row(item, 'prop')))));
  return section('prop', groups);
}
