// Decision: one decision whole, as `status` gives it by name, beside what
// `check` finds of its anchors, the two read together before the place is
// drawn. Its state and provenance; the ledger of its choice and the
// alternatives it rejected, a revision marked against the text the owner
// accepted, and on a broken decision each name that breaks its rule; the
// prompt that fixes the code, why, and the prompt that repairs its stale
// anchors, `f` copying the first, the one that shows its key; and beside
// it the tree of what it leans on, what leans on it, what it is anchored
// to, the proof `status` says holds it and the one a revision proposes in
// its place, and its nearest likely duplicate. An
// anchor `check` gives a finding of reads as that finding, what git tells
// included; one it gives none of, as this tree reads it; a test a proof
// names reads alike. A decision of
// the queue has the walk's stepper, `j` and `k`. One that waits for the
// owner is a question, answered in its bar: a proposal accepted, `a`,
// rejected, `r`, or an alternative preferred by its number; a removal or
// merge, drawn as what it would take away, confirmed or kept. An answer
// is a mark, `u` taking it back, until the marks are sent.

/** @import { StatusResult } from './types/routes.js' */
/** @import { Answer } from './api.js' */
/** @import { Finding } from './glyph.js' */
/** @import { Key, View, Where } from './shell.js' */
/** @import { State } from './logic/state.js' */
/** @import { Mark } from './logic/marks.js' */

import { ask } from './api.js';
import { keepQueued, mark, markOf, ring, unmark } from './answers.js';
import { h, kbd, promptBlock } from './dom.js';
import { WORD, bareGlyph, findingOf, marked, offence, removalGlyph } from './glyph.js';
import { diff } from './logic/diff.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { more, undecidedAbout } from './logic/rules.js';
import { exhausted, stateOf } from './logic/state.js';
import { readQueue } from './pages.js';
import { cuts, stopped } from './shell.js';

/** @typedef {NonNullable<StatusResult['decision']>} Whole */
/** What a rule finds in this tree. @typedef {NonNullable<NonNullable<Whole['rules']>['governing']>} Judgment */
/** A proof, as a decision's text holds it. @typedef {NonNullable<Whole['proof']>} Proof */
/** A test a proof names, as this tree reads it. @typedef {NonNullable<NonNullable<Whole['tests']>['governing']>} Tested */

/** The head of the alternatives: options while the decision waits for the owner, rejected once accepted. @type {Record<Whole['status'], string>} */
const OPTIONS = { proposed: 'Options', accepted: 'Rejected' };

/** The alternatives a key prefers: `1` to `9`. */
const KEYED_OPTIONS = 9;

/**
 * What the owner can answer of a decision: nothing once it is accepted
 * with no removal waiting; a proposal, its alternatives preferred by
 * number; or a removal, confirmed or kept.
 * @typedef {'none' | 'proposal' | 'removal'} Question
 */

/**
 * What the owner can answer of `whole`.
 * @param {Whole} whole
 * @returns {Question}
 */
function questionOf(whole) {
  if (whole.removal) return 'removal';
  switch (whole.status) {
    case 'proposed': return 'proposal';
    case 'accepted': return 'none';
    default: return exhausted(whole.status);
  }
}

/**
 * The Decision place of the decision `name`.
 * @param {string} name
 * @returns {Promise<View>}
 */
export async function decision(name) {
  /** @type {Where} */
  const where = { tab: 'review', crumbs: [{ label: 'Review', href: href({ place: 'review' }) }, { label: name }] };
  const [answer, check, queue] = await Promise.all([
    ask('/api/status', { section: 'decision', name }), ask('/api/check/decision', { decision: name }), readQueue()]);
  if (queue.kind === 'result') keepQueued(queue.items);
  if (answer.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(answer)), keys: [], up: href({ place: 'review' }) };
  const whole = answer.result.decision;
  if (!whole) throw new Error('status gave its decision section with no decision');
  const order = queue.kind === 'result' ? queue.items.map((item) => item.decision) : [];
  const at = order.indexOf(name);
  const total = queue.kind === 'result' ? queue.results[0].queue?.total ?? 0 : 0;
  const previous = at > 0 ? order[at - 1] ?? null : null;
  const next = at >= 0 ? order[at + 1] ?? null : null;
  const question = questionOf(whole);
  const node = page(whole, answer.result, check, question);
  const copy = node.querySelector('.pcopy');
  const options = question === 'proposal' ? Math.min(whole.alternatives.length, KEYED_OPTIONS) : 0;
  /** @type {Key[]} */
  const answering = question === 'none' ? [] : [
    ['a', question === 'removal' ? 'confirm' : 'accept'], ['r', question === 'removal' ? 'keep' : 'reject'],
    ...(options > 0 ? /** @type {Key[]} */ ([[options === 1 ? '1' : `1-${options}`, 'prefer']]) : []),
    ...(markOf(name) ? /** @type {Key[]} */ ([['u', 'unmark']]) : [])];
  /** @type {Key[]} */
  const keys = [...answering, ...(at >= 0 ? /** @type {Key[]} */ ([['j', 'next'], ['k', 'previous']]) : []), ...(copy ? /** @type {Key[]} */ ([['f', 'copy the prompt']]) : []), ['esc', 'review']];
  /** @param {Mark} chosen */
  const answerWith = (chosen) => mark({ name, key: whole.key, choice: whole.choice, mark: chosen });
  return {
    where: at >= 0 ? { ...where, step: { previous, next, at: at + 1, of: total } } : where,
    node,
    keys,
    up: href({ place: 'review' }),
    onKey: (key) => {
      if (key === 'f' && copy instanceof HTMLElement) {
        copy.click();
        return true;
      }
      if (question !== 'none' && (key === 'a' || key === 'r')) {
        answerWith({ answer: key === 'a' ? 'accept' : 'reject' });
        return true;
      }
      // Every digit is the question's while one is shown: one past its
      // alternatives does nothing.
      if (question !== 'none' && /^[1-9]$/.test(key)) {
        const option = Number(key);
        if (option <= options) answerWith({ answer: 'prefer', option });
        return true;
      }
      if (key === 'u') return unmark(name);
      const to = key === 'j' ? next : key === 'k' ? previous : null;
      if (to === null) return false;
      location.hash = href({ place: 'decision', name: to });
      return true;
    },
  };
}

/**
 * The place's element.
 * @param {Whole} whole
 * @param {StatusResult} result what it was read in, for what it cut
 * @param {Answer<'/api/check/decision'>} check what `check` finds of its anchors
 * @param {Question} question what the owner can answer of it
 * @returns {HTMLElement}
 */
function page(whole, result, check, question) {
  const state = stateOf(whole);
  return h('div', { class: 'scroll', 'data-scroll': true },
    h('div', { class: `col ${state}` },
      h('div', { class: 'dbar' },
        h('div', { class: 'st' },
          h('span', { class: 'dst' }, bareGlyph(state), h('b', {}, WORD[state])),
          h('span', { class: 'pv' },
            h('span', { class: 'mono' }, visible(whole.component)),
            whole.origin ? h('span', {}, h('i', {}, 'by '), whole.origin) : null,
            h('span', {}, h('i', {}, 'recorded '), whole.created.slice(0, 10)))),
        answerBar(whole, question),
        cuts([result])),
      h('div', { class: 'dbody' },
        h('div', { class: 'dmain' }, removal(whole), ledger(whole, question === 'proposal'), dropped(whole),
          whole.rules?.fix_prompt ? h('div', { class: 'block' }, promptBlock('The fix, for an agent', whole.rules.fix_prompt, 'f')) : null,
          h('div', { class: 'block' }, h('h2', { class: 'lab' }, 'Why'),
            h('p', { class: 'reason' }, whole.accepted_text ? marked(whole.accepted_text.reason, whole.reason) : whole.reason)),
          repair(check, whole.rules?.fix_prompt === undefined)),
        where(whole, check))));
}

/**
 * What `check` says beside the reason: why it gave no result, or the
 * prompt that repairs the decision's stale anchors and what it cut;
 * nothing when it gives neither. The prompt shows the key `f` copies
 * when `keyed`, no fix prompt above it taking the key.
 * @param {Answer<'/api/check/decision'>} check
 * @param {boolean} keyed
 * @returns {HTMLElement | null}
 */
function repair(check, keyed) {
  if (check.kind !== 'result') return h('div', { class: 'block' }, stopped(check));
  const prompt = check.result.repair_prompt;
  const cut = cuts([check.result]);
  if (!prompt && !cut) return null;
  return h('div', { class: 'block' }, prompt ? promptBlock('The repair, for an agent', prompt, keyed ? 'f' : undefined) : null, cut);
}

/**
 * The bar the owner answers `whole` in: the mark it holds, then a
 * proposal's accept and reject, or a removal's confirm and keep, each
 * with its key; nothing on a decision nothing of which waits.
 * @param {Whole} whole
 * @param {Question} question
 * @returns {HTMLElement | null}
 */
function answerBar(whole, question) {
  if (question === 'none') return null;
  const held = markOf(whole.decision);
  /** @param {'accept' | 'reject'} answer @param {string} label @param {string} key */
  const button = (answer, label, key) => h('button', {
    type: 'button', class: 'abtn', 'aria-pressed': held?.answer === answer ? 'true' : 'false',
    on: { click: () => { mark({ name: whole.decision, key: whole.key, choice: whole.choice, mark: { answer } }); } },
  }, label, kbd(key));
  const removing = question === 'removal';
  return h('div', { class: 'abar', role: 'group', 'aria-label': 'Your answer' },
    held ? ring(held) : null,
    button('accept', removing ? 'Confirm the removal' : 'Accept', 'a'),
    button('reject', removing ? 'Keep it' : 'Reject', 'r'),
    held ? h('button', { type: 'button', class: 'abtn quiet', on: { click: () => { unmark(whole.decision); } } }, 'Unmark', kbd('u')) : null);
}

/**
 * The removal or merge of `whole` that waits for the owner, as what it
 * would take away: the accepted text below goes, on a merge into the
 * survivor named, on a remove with the edges that named it pointed where
 * it says; and whether it still governs until the owner answers or
 * stopped governing when it was made. Nothing when none waits.
 * @param {Whole} whole
 * @returns {HTMLElement | null}
 */
function removal(whole) {
  const waiting = whole.removal;
  if (!waiting) return null;
  const into = waiting.merge_into;
  const heir = waiting.repoint_to;
  return h('section', { class: 'rmv', 'aria-label': 'The removal that waits' },
    h('p', { class: 'rmh' }, removalGlyph(),
      into === undefined
        ? h('b', {}, 'Removed: the accepted text below goes')
        : h('b', {}, 'Merged into ', h('a', { href: href({ place: 'decision', name: into }) }, visible(into)), ': the accepted text below goes')),
    heir === undefined ? null : h('p', {}, 'What named it names ', h('a', { href: href({ place: 'decision', name: heir }) }, visible(heir)), ' instead.'),
    h('p', { class: 'quiet' }, waiting.stopped
      ? 'It stopped governing when the removal was made; keeping it returns it, and what the removal did stands.'
      : 'It governs until you answer.'),
    waiting.origin ? h('p', { class: 'pv' }, h('i', {}, 'by '), waiting.origin) : null);
}

/**
 * The choice at the head of the alternatives it rejected; a revision's
 * choice marked against the accepted one, shown as `was` where the
 * revision changed it; on a broken decision, each name that breaks the
 * rule that governs it, then how many more `check` lists. Where the
 * owner answers a proposal, the choice's hang holds `a`, recommended,
 * and each of the first alternatives' its number.
 * @param {Whole} whole
 * @param {boolean} asked whether the owner answers it as a proposal
 * @returns {HTMLElement}
 */
function ledger(whole, asked) {
  const accepted = whole.accepted_text;
  const changed = accepted ? diff(accepted.choice, whole.choice).some((part) => part.op !== 'same') : false;
  const choice = accepted && changed ? marked(accepted.choice, whole.choice) : [whole.choice];
  const held = markOf(whole.decision);
  const options = whole.alternatives.map((alternative, at) => h('li', { class: `dvr${alternative.added ? ' dv-added' : ''}` },
    asked && at < KEYED_OPTIONS
      ? h('span', { class: 'dvs' }, held?.answer === 'prefer' && held.option === at + 1 ? ring(held) : kbd(String(at + 1)))
      : h('span', { class: 'dvs', 'aria-hidden': 'true' }, '\u2212'),
    h('span', { class: 'dvo' }, alternative.text, alternative.added ? h('i', { class: 'dvt' }, 'added') : null)));
  return h('section', { class: 'dver', 'aria-label': 'The choice and its alternatives' },
    h('div', { class: 'dvh' }, asked ? h('span', { class: 'dvs' }, kbd('a')) : h('span', { class: 'dvs', 'aria-hidden': 'true' }, '+'),
      h('div', { class: 'dvc' }, h('h1', { class: whole.choice.length > 160 ? 'long' : '' }, choice),
        asked ? h('p', { class: 'drec' }, 'recommended') : null,
        accepted && changed ? h('p', { class: 'dwas' }, h('b', {}, 'was'), accepted.choice) : null)),
    whole.broken ? breaches(whole.rules?.governing) : null,
    h('div', { class: 'dvk' }, h('span'), h('h2', {}, OPTIONS[whole.status])),
    options.length > 0 ? h('ul', { class: 'dvl' }, options) : h('p', { class: 'dvnone' }, 'No alternative'));
}

/**
 * The names that break the rule a judgment is of, in mono, then how many
 * more it left out.
 * @param {Judgment | undefined} judgment
 * @returns {HTMLElement}
 */
function breaches(judgment) {
  const left = more(judgment?.offences_omitted);
  return h('ul', { class: 'dbrk', 'aria-label': 'Names that break its rule' },
    (judgment?.offences ?? []).map((breach) => h('li', {}, offence(breach))),
    left ? h('li', { class: 'quiet' }, left) : null);
}

/**
 * The alternatives of the accepted text a revision drops, hung under the
 * ledger; nothing when it drops none.
 * @param {Whole} whole
 * @returns {HTMLElement | null}
 */
function dropped(whole) {
  const removed = (whole.accepted_text?.alternatives ?? []).filter((alternative) => alternative.removed);
  if (removed.length === 0) return null;
  return h('div', { class: 'dvgone' }, h('p', { class: 'dvgl' }, h('b', {}, 'Dropped'), ' from the accepted text'),
    h('ul', { class: 'dvl' }, removed.map((alternative) => h('li', { class: 'dvr' },
      h('span', { class: 'dvs', 'aria-hidden': 'true' }, '\u2212'), h('span', { class: 'dvo' }, alternative.text)))));
}

/**
 * A branch of the tree: its label, then its rows.
 * @param {string} label
 * @param {Array<Node>} rows
 * @param {boolean} last
 * @returns {HTMLElement | null}
 */
function branch(label, rows, last) {
  if (rows.length === 0) return null;
  return h('div', { class: `wb${last ? ' end' : ''}` }, h('p', { class: 'wl' }, label), h('div', { class: 'wfiles' }, rows));
}

/**
 * A row naming another decision.
 * @param {string} name
 * @returns {HTMLElement}
 */
function named(name) {
  return h('a', { class: 'srow', href: href({ place: 'decision', name }) }, h('b', {}, visible(name)));
}

/**
 * The tree beside the ledger: the decision's name, then what it leans
 * on, what leans on it with how many more the command left out, and its
 * anchors. Then the proof `status` says holds it, and the one a revision
 * proposes in its place where it proposes another; last its nearest
 * likely duplicate.
 * @param {Whole} whole
 * @param {Answer<'/api/check/decision'>} check
 * @returns {HTMLElement}
 */
function where(whole, check) {
  const leaned = whole.dependents.items.map(named);
  const { omitted, more } = whole.dependents;
  if (omitted) leaned.push(h('p', { class: 'srow quiet' }, more ? `${omitted} more: ${more}` : `${omitted} more`));
  const duplicate = whole.duplicates[0];
  const items = check.kind === 'result' ? check.result.anchors : [];
  /** @type {Map<string, Finding>} */
  const checked = new Map(items.filter((item) => item.part === 'anchor').map((item) => [item.anchor, item.finding]));
  /** @type {Map<string, Finding>} */
  const proved = new Map(items.filter((item) => item.part === 'proof').map((item) => [item.anchor, item.finding]));
  const anchors = whole.anchors.map((anchor) => anchorRow(anchor, checked.get(anchor.anchor)));
  const proposes = whole.proposes_other_proof;
  const governing = held(whole.governing_proof, whole.rules?.governing, whole.tests?.governing, proved);
  return h('aside', { class: 'where', 'aria-label': 'Where it sits' },
    h('p', { class: 'wme' }, h('span', { class: 'wnm' }, visible(whole.decision))),
    branch('leans on', whole.depends_on.map(named), false),
    branch('leaned on by', leaned, false),
    branch('anchored to', anchors, false),
    branch('held by', governing, !proposes && !duplicate),
    proposes
      ? branch('a revision proposes', held(whole.proof, whole.rules?.revised, whole.tests?.revised, proved), !duplicate)
      : null,
    duplicate ? branch('likely duplicate', [named(duplicate.decision)], true) : null);
}

/** The word of each result of a rule. @type {Record<Judgment['result'], string>} */
const RESULT = { broken: 'broken', unknown_node: 'unknown node', undecided: 'undecided', held: 'held' };

/**
 * The rows of what holds a decision: `proof`'s rule, its result as
 * `judgment` finds it, the names it cannot judge that the judgment lists
 * and how many more, then its `nodes` and its `names_only`, an entry
 * that names no node struck; or `proof`'s test, read as an anchor is, by
 * `check`'s finding of it in `proved` or as `tested` reads it here; an
 * open ring, `on trust`, without one.
 * @param {Proof | undefined} proof
 * @param {Judgment | undefined} judgment
 * @param {Tested | undefined} tested
 * @param {Map<string, Finding>} proved `check`'s findings of the tests proofs name
 * @returns {HTMLElement[]}
 */
function held(proof, judgment, tested, proved) {
  if (!proof) return [h('p', { class: 'srow trust' }, h('b', {}, h('span', { class: 'hb trust' }, 'on trust')))];
  const { rule, test } = proof;
  if (test !== undefined) {
    if (tested === undefined) throw new Error(`status read no test \`${test.file}::${test.symbol}\` its proof names`);
    return [h('p', { class: 'srow rl' }, h('b', {}, 'test')), anchorRow(tested, proved.get(tested.anchor))];
  }
  if (rule === undefined) throw new Error('status gave a proof that is neither a rule nor a test');
  const unknown = new Set(judgment?.unknown_nodes ?? []);
  const result = judgment ? RESULT[judgment.result] : '';
  /** @param {string} entry */
  const entryRow = (entry) => (unknown.has(entry)
    ? h('p', { class: 'srow unres' }, h('b', {}, visible(entry)), h('span', { class: 'fd' }, h('b', {}, 'unknown node')))
    : h('p', { class: 'srow' }, h('b', {}, visible(entry))));
  return [
    h('p', { class: `srow rl ${judgment?.result ?? ''}` }, h('b', {}, rule.ordered ? 'rule, ordered' : 'rule'), h('span', {}, result)),
    ...undecidedRows(judgment),
    h('p', { class: 'wk' }, 'nodes'), ...rule.nodes.map(entryRow),
    h('p', { class: 'wk' }, 'names_only'),
    ...(rule.names_only.length > 0 ? rule.names_only.map(entryRow) : [h('p', { class: 'srow quiet' }, h('b', {}, 'none'))]),
  ];
}

/**
 * The names `judgment` lists that its rule cannot judge, under their
 * word, each a row of its file and line and what else it is about, then
 * how many more it left out; none where it lists none.
 * @param {Judgment | undefined} judgment
 * @returns {HTMLElement[]}
 */
function undecidedRows(judgment) {
  const undecided = judgment?.undecided ?? [];
  if (undecided.length === 0) return [];
  const left = more(judgment?.undecided_omitted);
  return [
    h('p', { class: 'wk' }, 'undecided'),
    ...undecided.map((name) => {
      const [at, ...rest] = undecidedAbout(name).map(visible);
      return h('p', { class: 'srow quiet' }, h('b', {}, at), h('span', { class: 'fd' }, rest.map((text) => h('span', {}, text))));
    }),
    ...(left ? [h('p', { class: 'srow quiet' }, h('b', {}, left))] : []),
  ];
}

/**
 * How a row reads by its finding: struck in the state of an anchor that
 * does not resolve when it counts as not resolving, quiet when the
 * finding is no fault of the anchor.
 * @param {Finding} finding
 * @returns {State | 'quiet'}
 */
function tone(finding) {
  return finding.not_resolving ? 'unres' : 'quiet';
}

/**
 * An anchor: a door to its file at its definition, plain for a
 * directory, beside the finding `check` gives of it, a weak one; or, when
 * it does not resolve here, its finding, `check`'s or this tree's when
 * `check` gave no result.
 * @param {Whole['anchors'][number]} anchor
 * @param {Finding | undefined} checked `check`'s finding of it
 * @returns {HTMLElement}
 */
function anchorRow(anchor, checked) {
  if (anchor.finding) {
    const finding = checked ?? anchor.finding;
    return h('p', { class: `srow ${tone(finding)}` }, h('b', {}, visible(anchor.anchor)), findingOf(finding));
  }
  if (anchor.resolved) {
    const resolved = anchor.resolved;
    const spans = (resolved.definitions ?? []).map((definition) => `${definition.kind} ${definition.first_line}-${definition.last_line}`);
    const label = [h('b', {}, visible(anchor.anchor)), h('span', {}, spans.join(', ') || resolved.target), checked ? findingOf(checked) : null];
    const row = checked ? `srow ${tone(checked)}` : 'srow';
    if (resolved.file === undefined) return h('p', { class: row }, label);
    return h('a', { class: row, href: href({ place: 'file', file: resolved.file, line: resolved.definitions?.[0]?.first_line ?? null, changes: false }) }, label);
  }
  return exhausted(anchor);
}
