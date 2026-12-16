// Review: what waits for the owner. First a band: what waits for the
// owner's answer, and a reading of the graph's errors, of the names that
// break a rule and of the anchors and rule entries `check` fails on, each
// a chip that jumps to its section. It reads the count of each group of
// the queue, and how many decisions the owner accepted or have a proof.
// Then each decision broken with the fix for an agent; what `check` finds
// beyond anchors and the errors of rules, each list in its order; and the
// anchors and rule entries that do not resolve. Then the queue in its
// order, a decision in the section of the group the queue gives it, the
// rest by each run of one change, each row with what holds its decision and
// the owner's mark on it, a change's local proposals marked accepted
// together. Under the revisions, each accepted decision taken away: one
// whose removal or merge waits, with the survivor and whether it still
// governs, answered on its Decision place, and one the change under
// review removed, merged away or deleted, with the command that restores
// it, a decision both read drawn once. Anchor and proof warnings and
// notes follow the queue. Above all, what the answers last
// sent wrote. `check` is asked each time the place opens, as other
// worktrees are no part of the change stamp.

/** @import { StatusResult, CheckResult } from './types/routes.js' */
/** @import { View, Where } from './shell.js' */
/** @import { State } from './logic/state.js' */
/** @import { QueueItem as Item, RulesItem } from './pages.js' */
/** @import { Pages } from './pages.js' */
/** @import { ItemOf } from './change.js' */
/** @import { Stop } from './logic/query.js' */

import { keepQueued, lastAnswer, mark, markOf, ring } from './answers.js';
import { acceptedChanges } from './change.js';
import { copyButton, h, promptBlock } from './dom.js';
import { COUNTED, bareGlyph, findingOf, glyph, heldBy, marked, offence, removalGlyph } from './glyph.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { about, more } from './logic/rules.js';
import { runs } from './logic/runs.js';
import { exhausted } from './logic/state.js';
import { afterPosition, afterRules, readAll, readQueue } from './pages.js';
import { cuts, stopped } from './shell.js';

/** What the band says of the anchors `check` fails on: anchors, not decisions. */
const FAILING = 'anchors fail check';

/** What the band says of the rule entries `check` fails on: entries, not decisions. */
const ENTRIES_FAILING = 'unresolved rule entries';

/** What the band says of the names `check` fails on as breaking a rule: names, not decisions. */
const BREAKING = 'names break a rule';

/** What the band's hero number counts: what waits for the owner's answer. */
const WAITING = 'to answer';

/** What the band says of the errors `check` fails on that are the graph's own. */
const GRAPH_FAILING = 'graph errors fail check';

/**
 * The Review place.
 * @returns {Promise<View>}
 */
export async function review() {
  /** @type {Where} */
  const where = { tab: 'review', crumbs: [{ label: 'Review' }] };
  const [queue, check, rules, changed] = await Promise.all([
    readQueue(), readAll('/api/check', {}, afterPosition), readAll('/api/status', { section: 'rules' }, afterRules), acceptedChanges()]);
  if (queue.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(queue)), keys: [] };
  keepQueued(queue.items);
  const { counts } = queue.results[0];
  if (!counts.queue) throw new Error('status gave its queue section with no queue counts');
  const { items } = queue;
  const failing = check.kind === 'result' ? check.results[0].counts : null;
  const choices = new Map(items.map((item) => [item.decision, item.choice]));
  /** @type {Sections} */
  const sections = {
    beyond: check.kind === 'result' ? beyondAnchors(check.results) : null,
    broken: broken(rules),
    unres: check.kind === 'result' ? notResolving(check.results) : section('unres', [stopped(check)]),
    ask: flagged(items.filter((item) => item.group === 'asks_first'), 'ask'),
    rev: flagged(items.filter((item) => item.group === 'revision'), 'rev'),
  };
  const node = h('div', { class: 'scroll', 'data-scroll': true },
    h('div', { class: 'home' },
      band(counts, counts.queue, failing, sections),
      lastAnswer((name) => choices.get(name)),
      cuts(queue.results),
      sections.broken,
      check.kind === 'result' ? cuts(check.results) : null,
      sections.beyond,
      sections.unres,
      sections.ask,
      sections.rev,
      gone(items.filter((item) => item.group === 'removal'), changed),
      byChange(items.filter((item) => item.group === 'proposal')),
      check.kind === 'result' ? anchorNotes(check.results) : null));
  return { where, node, keys: [['1', 'review'], ['2', 'system']] };
}

/**
 * The sections the band's chips jump to, each `null` where it is not
 * drawn: what `check` finds beyond anchors, and the sections of a state.
 * @typedef {{ beyond: HTMLElement | null, broken: HTMLElement | null, unres: HTMLElement | null, ask: HTMLElement | null, rev: HTMLElement | null }} Sections
 */

/**
 * A chip of the band, of class `kind`: its count under `word`, after
 * `glyph`, a button that brings `target` into view where it is drawn.
 * @param {string} kind
 * @param {Node[]} glyph
 * @param {number} count
 * @param {string} word
 * @param {HTMLElement | null} target
 * @returns {HTMLElement}
 */
function chip(kind, glyph, count, word, target) {
  const parts = [...glyph, h('b', {}, String(count)), word];
  const shown = target === null
    ? h('span', { class: kind }, parts)
    : h('button', { type: 'button', class: kind, on: { click: () => target.scrollIntoView() } }, parts);
  return h('li', {}, shown);
}

/**
 * The band: what waits for the owner's answer, a reading of the errors
 * `check` fails on and of each mark present, each a chip that jumps to
 * its section. The meters show how many decisions the owner accepted,
 * how many have a rule and how many name a test.
 * With no decisions, a link to the code replaces the meters.
 * @param {StatusResult['counts']} graph what `status` counts of the graph
 * @param {NonNullable<StatusResult['counts']['queue']>} counts
 * @param {CheckResult['counts'] | null} failing what `check` counts, `null` when it gave no result
 * @param {Sections} sections
 * @returns {HTMLElement}
 */
function band(graph, counts, failing, sections) {
  /** @type {Array<[State, number, string, HTMLElement | null]>} */
  const present = [
    ['broken', failing?.broken_errors ?? 0, BREAKING, sections.broken],
    ['unres', failing?.anchor_errors ?? 0, FAILING, sections.unres],
    ['unres', failing?.unresolved_entry_errors ?? 0, ENTRIES_FAILING, sections.unres],
    ['ask', counts.groups.asks_first, COUNTED.ask, sections.ask], ['rev', counts.groups.revision, COUNTED.rev, sections.rev]];
  const graphErrors = failing?.graph_errors ?? 0;
  const readings = [
    graphErrors > 0 ? chip('bc', [], graphErrors, GRAPH_FAILING, sections.beyond) : null,
    ...present.filter(([, count]) => count > 0)
      .map(([state, count, word, target]) => chip(`bc ${state}`, [bareGlyph(state)], count, word, target)),
  ].filter((reading) => reading !== null);
  return h('section', { class: 'hband', 'aria-label': 'What waits' },
    h('div', { class: 'hero' },
      h('p', { class: 'hh' }, h('span', { class: 'hn' }, String(graph.waiting)), WAITING),
      readings.length > 0 ? h('ul', { class: 'hchips' }, readings) : null),
    h('div', { class: 'hread' }, graph.decisions === 0
      ? h('p', {}, h('strong', {}, 'No decisions yet. '), 'Pick a file in ',
        h('a', { href: href({ place: 'system', node: null }) }, 'System'),
        ' and ask your agent which contract the file defines and which test checks it.')
      : [
        reading(counts.accepted, 'accepted by you', `of ${graph.decisions}`, graph.decisions),
        reading(graph.by_rule, 'with a rule', `of ${graph.decisions}`, graph.decisions),
        reading(graph.by_test, 'with a named test', `${graph.on_trust} on trust`, graph.decisions)]));
}

/**
 * A reading of the band: `count` under its word, beside what it is read
 * against, over a meter filled by `count` of `of`.
 * @param {number} count
 * @param {string} word
 * @param {string} against
 * @param {number} of the nonzero decision count
 * @returns {HTMLElement}
 */
function reading(count, word, against, of) {
  const fill = h('i', {});
  fill.style.width = `${(100 * count) / of}%`;
  return h('p', { class: 'ri' }, h('b', {}, String(count)), h('span', {}, word), h('em', {}, against),
    h('span', { class: 'mt', 'aria-hidden': 'true' }, fill));
}

/** Each section's head, which states no count. @type {Record<State, string>} */
const HEADS = {
  broken: 'Broken',
  unres: 'Does not resolve',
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
 * What `check` finds beyond what the sections of a state show, its
 * anchors and the errors of its rules, which Broken and Does not resolve
 * draw. Each of its other lists that holds an item is shown under its
 * key in the order of its schema, each item in the command's order;
 * nothing when every list is empty. No item is a link: a file of the graph is no place
 * of the page, and a rule's finding shows its decision by name.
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
    ['accepted', pages.flatMap((page) => page.accepted)
      .map((item) => finding(item.severity, h('span', { class: 'ch mono' }, visible(item.decision)),
        [item.change, ...(item.restore === undefined ? [] : [visible(item.restore)])]))],
    ['non_canonical', pages.flatMap((page) => page.non_canonical)
      .map((file) => finding(file.severity, h('span', { class: 'ch mono' }, visible(file.file)), []))],
    ['unread_worktrees', pages.flatMap((page) => page.unread_worktrees)
      .map((unread) => finding(unread.severity, said(unread.cause), unread.worktree === undefined ? [] : [visible(unread.worktree)]))],
    ['rules', pages.flatMap((page) => page.rules).filter((rule) => rule.finding.severity !== 'error')
      .map((rule) => finding(rule.finding.severity, h('span', { class: 'ch mono' }, visible(rule.decision)),
        [rule.finding.kind, rule.rule, ...about(rule.finding).map(visible)]))],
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
 * Each decision broken, in the order of the rules section, as a card:
 * its choice, a door to it, each offending name its rule lists, and the
 * fix for an agent; why the section is not read, when it is not; nothing
 * when none is broken.
 * @param {Pages<'/api/status'>} rules
 * @returns {HTMLElement | null}
 */
function broken(rules) {
  if (rules.kind !== 'result') return section('broken', [stopped(rules)]);
  const cards = rules.results.flatMap((page) => page.rules?.items ?? [])
    .flatMap((item) => (item.fix_prompt === undefined ? [] : [card(item, item.fix_prompt)]));
  if (cards.length === 0) return null;
  return section('broken', [cuts(rules.results), ...cards].filter((node) => node !== null));
}

/**
 * The card of the decision `item` names, broken, whose fix is `prompt`.
 * @param {RulesItem} item
 * @param {string} prompt
 * @returns {HTMLElement}
 */
function card(item, prompt) {
  const governing = item.governing;
  const left = more(governing?.offences_omitted);
  return h('div', { class: 'bcard' },
    h('a', { class: 'bch', href: href({ place: 'decision', name: item.decision }) },
      glyph('broken'), h('span', { class: 'ch' }, item.choice), heldBy('rule')),
    h('ul', { class: 'bofs' }, (governing?.offences ?? []).map((breach) => h('li', {}, offence(breach))),
      left ? h('li', { class: 'quiet' }, left) : null),
    promptBlock('The fix, for an agent', prompt));
}

/**
 * An anchor or a test named as proof, linked to its decision.
 * @param {CheckResult['anchors'][number]} anchor
 * @returns {HTMLElement}
 */
function anchorRow({ decision, anchor, part, finding }) {
  return h('a', { class: 'ql', href: href({ place: 'decision', name: decision }) },
    finding.severity === 'error' ? glyph('unres') : null,
    h('span', { class: 'tx' }, h('span', { class: 'ch mono' }, visible(anchor)),
      h('span', { class: 'fd' }, part, h('span', { class: 'mono' }, visible(decision))), findingOf(finding)),
    h('span', { class: 'meta' }, finding.severity));
}

/**
 * Nonblocking findings follow the queue so a long list leaves proposals in view.
 * @param {[CheckResult, ...CheckResult[]]} pages
 * @returns {HTMLElement | null}
 */
function anchorNotes(pages) {
  const rows = pages.flatMap((page) => page.anchors).filter((anchor) => anchor.finding.severity !== 'error').map(anchorRow);
  if (rows.length === 0) return null;
  return h('section', { class: 'sec' }, h('h2', { class: 'sh' }, 'Anchor and proof warnings and notes'), h('div', { class: 'rows' }, rows));
}

/**
 * What `check` fails on that does not resolve: each anchor with its
 * finding and repair, and each unresolved entry of a rule, one that holds
 * no file the walk takes, which no repair fixes; the prompt that has an agent apply the repairs;
 * nothing when none.
 * @param {[CheckResult, ...CheckResult[]]} pages
 * @returns {HTMLElement | null}
 */
function notResolving(pages) {
  const anchors = pages.flatMap((page) => page.anchors).filter((anchor) => anchor.finding.severity === 'error').map(anchorRow);
  const entries = pages.flatMap((page) => page.rules)
    .flatMap((rule) => (rule.finding.entry !== undefined && rule.finding.severity === 'error' ? [{ decision: rule.decision, entry: rule.finding.entry }] : []))
    .map(({ decision, entry }) => h('a', { class: 'ql', href: href({ place: 'decision', name: decision }) },
      glyph('unres'),
      h('span', { class: 'tx' }, h('span', { class: 'ch mono' }, h('s', {}, visible(entry))), h('span', { class: 'fd' }, h('b', {}, 'unresolved entry'))),
      h('span', { class: 'meta' }, h('span', { class: 'cp mono' }, visible(decision)))));
  const rows = [...anchors, ...entries];
  if (rows.length === 0) return null;
  const prompt = pages[0].repair_prompt;
  return section('unres', [h('div', { class: 'rows' }, rows), prompt ? promptBlock('The repair, for an agent', prompt) : null]
    .filter((node) => node !== null));
}

/**
 * A row of the queue: its state, its choice, a revision's choice marked
 * against the accepted one, the revision mark where the row's state is
 * another, what holds it and what depends on it.
 * @param {Item} item
 * @param {State} state
 * @returns {HTMLElement}
 */
function row(item, state) {
  const choice = item.accepted_choice === undefined ? [item.choice] : marked(item.accepted_choice, item.choice);
  const held = markOf(item.decision);
  return h('a', { class: 'ql', href: href({ place: 'decision', name: item.decision }) },
    glyph(state),
    h('span', { class: 'tx' }, h('span', { class: 'ch' }, choice)),
    h('span', { class: 'meta' },
      held ? ring(held) : null,
      item.revised && state !== 'rev' ? glyph('rev') : null,
      heldBy(item.held_by),
      item.dependent_count > 0
        ? h('span', { class: 'deps', title: `${item.dependent_count} decisions depend on it` }, `\u2191${item.dependent_count}`)
        : null,
      h('span', { class: 'cp mono' }, visible(item.component))));
}

/**
 * The accepted decisions taken away: each whose removal or merge waits
 * in the queue, in its order, then each other the change under review
 * removed, merged away or deleted; a decision both read is one row, with
 * what each gives. Why the change is not read, when it is not; nothing
 * when none is taken away.
 * @param {Item[]} queued the queue's items whose removal waits
 * @param {{ kind: 'result', items: Array<ItemOf<'accepted_changes'>>, results: Array<{ truncated?: Array<{ [key: string]: unknown }> }> } | Stop} changed
 * @returns {HTMLElement | null}
 */
function gone(queued, changed) {
  const reviewed = changed.kind === 'result' ? changed.items : [];
  const rows = takenOf(queued, reviewed).map(takenRow);
  const unread = changed.kind === 'result' ? null : stopped(changed);
  if (rows.length === 0 && unread === null) return null;
  return h('section', { class: 'sec rev' }, h('h2', { class: 'sh' }, GONE), unread,
    changed.kind === 'result' ? cuts(changed.results) : null, rows.length > 0 ? h('div', { class: 'rows' }, rows) : null);
}

/** The head of the accepted decisions taken away. */
const GONE = 'Removed, merged away or deleted';

/**
 * An accepted decision taken away, as one row draws it: its name, the
 * choice the owner accepted, how it goes, the survivor of a merge or
 * where a remove points what named it, whether it still governs where a
 * removal waits, the change's origin and the command that restores it;
 * and, where it waits in the queue, its item, which the owner answers.
 * @typedef {{ decision: string, choice: string, change: 'removed' | 'merged' | 'deleted', into: string | undefined, heir: string | undefined, governs: boolean | undefined, origin: string | undefined, restore: string | undefined, answer: string | undefined, queued: Item | undefined }} Taken
 */

/**
 * The decisions taken away that `queued`, the queue's items whose
 * removal waits, and `reviewed`, the change's accepted changes, give, a
 * name both give once.
 * @param {Item[]} queued
 * @param {Array<ItemOf<'accepted_changes'>>} reviewed
 * @returns {Taken[]}
 */
function takenOf(queued, reviewed) {
  const byName = new Map(reviewed.map((item) => [item.decision, item]));
  /** @type {Taken[]} */
  const waiting = queued.map((item) => {
    const read = byName.get(item.decision);
    const into = item.removal?.merge_into;
    return {
      decision: item.decision, choice: read?.accepted_choice ?? item.choice, change: into === undefined ? 'removed' : 'merged',
      into, heir: item.removal?.repoint_to, governs: item.removal ? !item.removal.stopped : undefined,
      origin: item.origin, restore: read?.restore, answer: read?.answer, queued: item,
    };
  });
  const asked = new Set(queued.map((item) => item.decision));
  /** @type {Taken[]} */
  const rest = reviewed.flatMap((item) => {
    if (asked.has(item.decision)) return [];
    /** @param {'removed' | 'merged' | 'deleted'} change @returns {Taken[]} */
    const one = (change) => [{
      decision: item.decision, choice: item.accepted_choice, change,
      into: change === 'merged' ? item.into : undefined, heir: change === 'removed' ? item.into : undefined,
      governs: item.governs, origin: item.origin, restore: item.restore, answer: item.answer, queued: undefined,
    }];
    switch (item.change) {
      case 'revised':
      case 'accepted':
      case 'accepted_by_hand': return [];
      case 'removed':
      case 'merged':
      case 'deleted': return one(item.change);
      default: return exhausted(item.change);
    }
  });
  return [...waiting, ...rest];
}

/** What each way of taking an accepted decision away is, in words. @type {Record<Taken['change'], string>} */
const TAKEN = { removed: 'removed', merged: 'merged into', deleted: 'file deleted' };

/**
 * The row of a decision taken away: `D`, the choice the owner accepted
 * struck, its name, how it goes and where, whether it still governs, the
 * mark on it; a door to its Decision place where its removal waits there
 * to be answered; and the restore to copy.
 * @param {Taken} taken
 * @returns {HTMLElement}
 */
function takenRow(taken) {
  const { queued } = taken;
  const held = markOf(taken.decision);
  const line = [
    removalGlyph(),
    h('span', { class: 'tx' },
      h('span', { class: 'ch' }, taken.choice),
      h('span', { class: 'fd' }, h('s', { class: 'mono' }, visible(taken.decision)),
        h('span', {}, TAKEN[taken.change], taken.into === undefined ? null : h('span', { class: 'mono' }, ` ${visible(taken.into)}`)),
        taken.heir === undefined ? null : h('span', {}, 'what named it names ', h('span', { class: 'mono' }, visible(taken.heir))),
        taken.governs === undefined ? null : h('span', {}, taken.governs ? 'governs until you answer' : 'no longer governs'))),
    h('span', { class: 'meta' }, held ? ring(held) : null, queued?.asks_first ? glyph('ask') : null,
      queued ? heldBy(queued.held_by) : null, taken.origin === undefined ? null : h('span', { class: 'cp' }, taken.origin))];
  const restore = taken.restore === undefined ? null
    : h('div', { class: 'grs' }, h('code', { class: 'mono' }, taken.restore),
      taken.answer === undefined ? null : h('span', { class: 'quiet' }, `answering ${taken.answer}`), copyButton(taken.restore));
  return h('div', { class: 'gone' },
    queued ? h('a', { class: 'ql', href: href({ place: 'decision', name: taken.decision }) }, line) : h('div', { class: 'ql' }, line),
    restore);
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
 * The rest of the queue by the change that last wrote it, each run of one
 * change in the queue's order, its proposals marked accepted together by
 * `Accept all`.
 * @param {Item[]} items
 * @returns {HTMLElement | null}
 */
function byChange(items) {
  if (items.length === 0) return null;
  /** @param {Item[]} grouped */
  const acceptAll = (grouped) => h('button', {
    type: 'button', class: 'abtn',
    on: { click: () => { mark(...grouped.map((item) => ({ name: item.decision, key: item.key, choice: item.choice, mark: /** @type {const} */ ({ answer: 'accept' }) }))); } },
  }, 'Accept all');
  const groups = runs(items, (item) => item.origin).map(({ key: origin, items: grouped }) => h('div', { class: 'chg' },
    h('h3', { class: 'chh' }, origin ?? h('i', {}, 'written under no change'), origin === undefined ? null : acceptAll(grouped)),
    h('div', { class: 'rows' }, grouped.map((item) => row(item, 'prop')))));
  return section('prop', groups);
}
