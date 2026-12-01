// Decision: one decision whole, as `status` gives it by name, beside what
// `check` finds of its anchors, the two read together before the place is
// drawn. Its state and provenance; the ledger of its choice and the
// alternatives it rejected, a revision marked against the text the owner
// accepted; why, and the prompt that repairs its stale anchors; and beside
// it the tree of what it leans on, what leans on it, what it is anchored
// to and its nearest likely duplicate. An anchor `check` gives a finding
// of reads as that finding, what git tells included; one it gives none of,
// as this tree reads it. A decision of the queue has the walk's stepper,
// `j` and `k`.

/** @import { StatusResult } from './types/routes.js' */
/** @import { Answer } from './api.js' */
/** @import { Finding } from './glyph.js' */
/** @import { View, Where } from './shell.js' */
/** @import { State } from './logic/state.js' */

import { ask } from './api.js';
import { h, promptBlock } from './dom.js';
import { WORD, bareGlyph, findingOf, marked } from './glyph.js';
import { diff } from './logic/diff.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { exhausted, stateOf } from './logic/state.js';
import { readQueue } from './pages.js';
import { cuts, stopped } from './shell.js';

/** @typedef {NonNullable<StatusResult['decision']>} Whole */

/** The head of the alternatives: options while the decision waits for the owner, rejected once accepted. @type {Record<Whole['status'], string>} */
const OPTIONS = { proposed: 'Options', accepted: 'Rejected' };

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
  if (answer.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(answer)), keys: [], up: href({ place: 'review' }) };
  const whole = answer.result.decision;
  if (!whole) throw new Error('status gave its decision section with no decision');
  const order = queue.kind === 'result' ? queue.items.map((item) => item.decision) : [];
  const at = order.indexOf(name);
  const total = queue.kind === 'result' ? queue.results[0].counts.proposed : 0;
  const previous = at > 0 ? order[at - 1] ?? null : null;
  const next = at >= 0 ? order[at + 1] ?? null : null;
  return {
    where: at >= 0 ? { ...where, step: { previous, next, at: at + 1, of: total } } : where,
    node: page(whole, answer.result, check),
    keys: at >= 0 ? [['j', 'next'], ['k', 'previous'], ['esc', 'review']] : [['esc', 'review']],
    up: href({ place: 'review' }),
    onKey: (key) => {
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
 * @returns {HTMLElement}
 */
function page(whole, result, check) {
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
        cuts([result])),
      h('div', { class: 'dbody' },
        h('div', { class: 'dmain' }, ledger(whole), dropped(whole),
          h('div', { class: 'block' }, h('h2', { class: 'lab' }, 'Why'),
            h('p', { class: 'reason' }, whole.accepted_text ? marked(whole.accepted_text.reason, whole.reason) : whole.reason)),
          repair(check)),
        where(whole, check))));
}

/**
 * What `check` says beside the reason: why it gave no result, or the
 * prompt that repairs the decision's stale anchors and what it cut;
 * nothing when it gives neither.
 * @param {Answer<'/api/check/decision'>} check
 * @returns {HTMLElement | null}
 */
function repair(check) {
  if (check.kind !== 'result') return h('div', { class: 'block' }, stopped(check));
  const prompt = check.result.repair_prompt;
  const cut = cuts([check.result]);
  if (!prompt && !cut) return null;
  return h('div', { class: 'block' }, prompt ? promptBlock('The repair, for an agent', prompt) : null, cut);
}

/**
 * The choice at the head of the alternatives it rejected; a revision's
 * choice marked against the accepted one, shown as `was` where the
 * revision changed it.
 * @param {Whole} whole
 * @returns {HTMLElement}
 */
function ledger(whole) {
  const accepted = whole.accepted_text;
  const changed = accepted ? diff(accepted.choice, whole.choice).some((part) => part.op !== 'same') : false;
  const choice = accepted && changed ? marked(accepted.choice, whole.choice) : [whole.choice];
  const options = whole.alternatives.map((alternative) => h('li', { class: `dvr${alternative.added ? ' dv-added' : ''}` },
    h('span', { class: 'dvs', 'aria-hidden': 'true' }, '\u2212'),
    h('span', { class: 'dvo' }, alternative.text, alternative.added ? h('i', { class: 'dvt' }, 'added') : null)));
  return h('section', { class: 'dver', 'aria-label': 'The choice and its alternatives' },
    h('div', { class: 'dvh' }, h('span', { class: 'dvs', 'aria-hidden': 'true' }, '+'),
      h('div', { class: 'dvc' }, h('h1', { class: whole.choice.length > 160 ? 'long' : '' }, choice),
        accepted && changed ? h('p', { class: 'dwas' }, h('b', {}, 'was'), accepted.choice) : null)),
    h('div', { class: 'dvk' }, h('span'), h('h2', {}, OPTIONS[whole.status])),
    options.length > 0 ? h('ul', { class: 'dvl' }, options) : h('p', { class: 'dvnone' }, 'No alternative'));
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
 * on, what leans on it with how many more the command left out, its
 * anchors and its nearest likely duplicate.
 * @param {Whole} whole
 * @param {Answer<'/api/check/decision'>} check
 * @returns {HTMLElement}
 */
function where(whole, check) {
  const leaned = whole.dependents.items.map(named);
  const { omitted, more } = whole.dependents;
  if (omitted) leaned.push(h('p', { class: 'srow quiet' }, more ? `${omitted} more: ${more}` : `${omitted} more`));
  const duplicate = whole.duplicates[0];
  /** @type {Map<string, Finding>} */
  const checked = new Map(check.kind === 'result' ? check.result.anchors.map((item) => [item.anchor, item.finding]) : []);
  const anchors = whole.anchors.map((anchor) => anchorRow(anchor, checked.get(anchor.anchor)));
  return h('aside', { class: 'where', 'aria-label': 'Where it sits' },
    h('p', { class: 'wme' }, h('span', { class: 'wnm' }, visible(whole.decision))),
    branch('leans on', whole.depends_on.map(named), false),
    branch('leaned on by', leaned, false),
    branch('anchored to', anchors, !duplicate),
    duplicate ? branch('likely duplicate', [named(duplicate.decision)], true) : null);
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
    return h('a', { class: row, href: href({ place: 'file', file: resolved.file, line: resolved.definitions?.[0]?.first_line ?? null }) }, label);
  }
  return exhausted(anchor);
}
