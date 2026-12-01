// Decision: one decision whole, as `status` gives it by name. Its state
// and provenance; the ledger of its choice and the alternatives it
// rejected, a revision marked against the text the owner accepted; why;
// and beside it the tree of what it leans on, what leans on it, what it
// is anchored to and its nearest likely duplicate. What git tells of its
// anchors is `check`'s, read once the place is shown: an anchor `check`
// names takes its severity, one it does not names what this tree says. A
// decision of the queue has the walk's stepper, `j` and `k`.

/** @import { StatusResult, CheckResult } from './types/routes.js' */
/** @import { View, Where } from './shell.js' */
/** @import { Route } from './logic/route.js' */
/** @import { Pages } from './pages.js' */

import { ask } from './api.js';
import { h, promptBlock } from './dom.js';
import { WORD, bareGlyph, marked } from './glyph.js';
import { diff } from './logic/diff.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';
import { exhausted, stateOf } from './logic/state.js';
import { afterPosition, afterQueue, readAll } from './pages.js';
import { cuts, stopped } from './shell.js';

/** @typedef {NonNullable<StatusResult['decision']>} Whole */
/** @typedef {Whole['anchors'][number]} AnchorReading */

/** The head of the alternatives: options while the decision waits for the owner, rejected once accepted. @type {Record<Whole['status'], string>} */
const OPTIONS = { proposed: 'Options', accepted: 'Rejected' };

/** How an anchor's row reads by the severity `check` gives it: a note, `pending` among them, is quiet. @type {Record<CheckResult['anchors'][number]['severity'], string>} */
const TONE = { error: 'unres', warning: 'quiet', note: 'quiet' };

/**
 * The Decision place of the decision `route.target` names.
 * @param {Route} route
 * @returns {Promise<View>}
 */
export async function decision(route) {
  const name = route.target ?? '';
  /** @type {Where} */
  const where = { tab: 'review', crumbs: [{ label: 'Review', href: '#/review' }, { label: name }] };
  const [answer, queue] = await Promise.all([
    ask('/api/status', { section: 'decision', name }),
    readAll('/api/status', { section: 'queue' }, afterQueue),
  ]);
  if (answer.kind !== 'result') return { where, node: h('div', { class: 'scroll' }, stopped(answer)), keys: [], up: '#/review' };
  const whole = answer.result.decision;
  if (!whole) return { where, node: h('div', { class: 'scroll' }), keys: [], up: '#/review' };
  const order = queue.kind === 'result' ? queue.results.flatMap((page) => page.queue?.items ?? []).map((item) => item.decision) : [];
  const at = order.indexOf(name);
  const total = queue.kind === 'result' ? queue.results[0]?.queue?.total ?? 0 : 0;
  const previous = at > 0 ? order[at - 1] ?? null : null;
  const next = at >= 0 ? order[at + 1] ?? null : null;
  const checked = h('div', { class: 'block' });
  const words = new Map(whole.anchors.map((anchor) => [anchor.anchor, anchorRow(anchor)]));
  return {
    where: at >= 0 ? { ...where, step: { previous, next, at: at + 1, of: total } } : where,
    node: page(whole, answer.result, checked, words),
    keys: at >= 0 ? [['j', 'next'], ['k', 'previous'], ['esc', 'review']] : [['esc', 'review']],
    up: '#/review',
    onKey: (key) => {
      const to = key === 'j' ? next : key === 'k' ? previous : null;
      if (to === null) return false;
      location.hash = href('decision', to);
      return true;
    },
    mounted: () => { readAll('/api/check', {}, afterPosition).then((check) => fill(whole, check, checked, words)); },
  };
}

/**
 * The place's element.
 * @param {Whole} whole
 * @param {StatusResult} result what it was read in, for what it cut
 * @param {HTMLElement} checked where `check`'s repair goes
 * @param {Map<string, HTMLElement>} rows each anchor's row, by anchor
 * @returns {HTMLElement}
 */
function page(whole, result, checked, rows) {
  const state = stateOf(whole);
  return h('div', { class: 'scroll', 'data-scroll': true },
    h('div', { class: `col dpage ds-${state}` },
      h('div', { class: 'dbar' },
        h('div', { class: 'st' },
          h('span', { class: 'dst' }, bareGlyph(state), h('b', {}, WORD[state])),
          h('span', { class: 'pv' },
            h('span', { class: 'mono' }, visible(whole.component)),
            whole.origin ? h('span', {}, h('i', {}, 'by '), whole.origin) : null,
            h('span', {}, h('i', {}, 'recorded '), whole.created.slice(0, 10)))),
        cuts([result], 'The decision\'s file holds it whole.')),
      h('div', { class: 'dbody' },
        h('div', { class: 'dmain' }, ledger(whole), dropped(whole),
          h('div', { class: 'block' }, h('h2', { class: 'lab' }, 'Why'),
            h('p', { class: 'reason' }, whole.accepted_text ? marked(whole.accepted_text.reason, whole.reason) : whole.reason)),
          checked),
        where(whole, rows))));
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
  return h('a', { class: 'srow', href: href('decision', name) }, h('b', {}, visible(name)));
}

/**
 * The tree beside the ledger: the decision's name, then what it leans
 * on, what leans on it with how many more the command left out, its
 * anchors and its nearest likely duplicate.
 * @param {Whole} whole
 * @param {Map<string, HTMLElement>} rows
 * @returns {HTMLElement}
 */
function where(whole, rows) {
  const leaned = whole.dependents.items.map(named);
  const { omitted, more } = whole.dependents;
  if (omitted) leaned.push(h('p', { class: 'srow quiet' }, more ? `${omitted} more: ${more}` : `${omitted} more`));
  const duplicate = whole.duplicates[0];
  const anchors = whole.anchors.flatMap((anchor) => rows.get(anchor.anchor) ?? []);
  return h('aside', { class: 'where', 'aria-label': 'Where it sits' },
    h('p', { class: 'wme' }, h('span', { class: 'wnm' }, visible(whole.decision))),
    branch('leans on', whole.depends_on.map(named), false),
    branch('leaned on by', leaned, false),
    branch('anchored to', anchors, !duplicate),
    duplicate ? branch('likely duplicate', [named(duplicate.decision)], true) : null);
}

/**
 * An anchor as the calling tree reads it: a door to its file at its
 * definition, plain for a directory, or struck when it does not resolve,
 * quiet when its finding is no fault of the anchor.
 * @param {AnchorReading} anchor
 * @returns {HTMLElement}
 */
function anchorRow(anchor) {
  if (anchor.finding) {
    const tone = anchor.finding.not_resolving ? 'unres' : 'quiet';
    return h('p', { class: `srow ${tone}`, title: anchor.finding.cause },
      h('b', {}, visible(anchor.anchor)), h('span', { class: 'fw' }, anchor.finding.kind));
  }
  if (anchor.resolved) {
    const resolved = anchor.resolved;
    const spans = (resolved.definitions ?? []).map((definition) => `${definition.kind} ${definition.first_line}-${definition.last_line}`);
    const label = [h('b', {}, visible(anchor.anchor)), h('span', {}, spans.join(', ') || resolved.target)];
    if (resolved.file === undefined) return h('p', { class: 'srow' }, label);
    return h('a', { class: 'srow', href: href('file', resolved.file, resolved.definitions?.[0]?.first_line ?? null) }, label);
  }
  return exhausted(anchor);
}

/**
 * `check`'s word of each anchor of `whole` it names, which takes its
 * severity, and the repair prompt when one of them carries a repair.
 * @param {Whole} whole
 * @param {Pages<'/api/check'>} check
 * @param {HTMLElement} checked
 * @param {Map<string, HTMLElement>} rows
 */
function fill(whole, check, checked, rows) {
  if (check.kind !== 'result') {
    checked.replaceChildren(stopped(check));
    return;
  }
  const own = check.results.flatMap((page) => page.anchors).filter((anchor) => anchor.decision === whole.decision);
  for (const anchor of own) {
    const row = rows.get(anchor.anchor);
    if (!row) continue;
    row.classList.remove('unres', 'quiet');
    row.classList.add(TONE[anchor.severity]);
    row.append(h('span', { class: `fq k-${anchor.severity}` }, anchor.repair ? `${anchor.kind}: repair ${anchor.repair}` : anchor.kind));
  }
  const prompt = check.results[0]?.repair_prompt;
  if (prompt && own.some((anchor) => anchor.repair !== undefined)) {
    checked.replaceChildren(promptBlock('The repair, for an agent', prompt), cuts(check.results) ?? '');
  }
}
