// The owner's answers on the page: the marks chosen, kept in the
// browser's local storage under the graph the server names, until they
// are sent, so a reload, the one a restart of the server asks for among
// them, keeps them, and a server of another graph on the same port reads
// none of them. Each still names the key of the text it was chosen for:
// each read of the queue drops a mark whose decision and key it no longer
// holds, and one whose text changes while a send is on its way is refused
// as changed. The control that sends them, in
// the frame of every place while marks exist; and what the last send
// answered, shown on Review until the next: what was written, each
// preference as the prompt for an agent, each answer refused with why,
// and the decisions whose text changed since the page read them, each
// read against the choice that was marked and answered anew. Nothing is
// written until the marks are sent, and then as one commit.

/** @import { Answer } from './api.js' */
/** @import { AcceptResult } from './types/routes.js' */
/** @import { Mark, Marked } from './logic/marks.js' */

import { forget, send } from './api.js';
import { h, kbd, promptBlock } from './dom.js';
import { marked } from './glyph.js';
import { answers, changed, marking, queued, restored, unmarking, unsent } from './logic/marks.js';
import { visible } from './logic/names.js';
import { href, parse } from './logic/route.js';
import { exhausted } from './logic/state.js';
import { stopped } from './shell.js';

/**
 * Where the marks are kept across a reload: under the graph the server
 * names in the document, `null` where it names none.
 */
const KEPT = graphKey(document.querySelector('meta[name="trurlic-graph"]')?.getAttribute('content') ?? '');

/**
 * The key the marks of the graph `graph` names are kept under, `null` for
 * no graph named.
 * @param {string} graph
 * @returns {string | null}
 */
function graphKey(graph) {
  return graph === '' ? null : `trurlic.marks.${graph}`;
}

/** The marks, in the order they were last chosen: those kept, at the page's load. @type {Marked[]} */
let marks = restored(kept());

/**
 * The marks kept, as their JSON; none where the browser keeps nothing
 * for the page.
 * @returns {string | null}
 */
function kept() {
  if (KEPT === null) return null;
  try {
    return localStorage.getItem(KEPT);
  } catch {
    return null;
  }
}

/** Keep the marks across a reload; where the browser refuses, memory alone holds them until it. */
function keep() {
  if (KEPT === null) return;
  try {
    localStorage.setItem(KEPT, JSON.stringify(marks));
  } catch {
    // Storage disabled or full: the marks hold for this load, as they would with nothing kept.
  }
}

/**
 * What the last send answered, with the marks it refused as changed;
 * `null` before any.
 * @type {{ answer: Answer<'/api/accept'>, changed: Array<{ name: string, choice: string }> } | null}
 */
let last = null;

/** Whether a send waits for its answer. */
let sending = false;

/** What draws the page again once the marks or the last answer change. @type {() => void} */
let redraw = () => {};

/**
 * Draw the page with `draw` whenever the marks or the last answer change.
 * @param {() => void} draw
 */
export function onChange(draw) {
  redraw = draw;
}

/**
 * The mark on `name`, if any.
 * @param {string} name
 * @returns {Mark | undefined}
 */
export function markOf(name) {
  return marks.find((entry) => entry.name === name)?.mark;
}

/**
 * Drop each mark whose decision and key `items`, the whole queue as a
 * place just read it, no longer hold, so the marks counted are those
 * drawn; the place being drawn reads them after.
 * @param {Array<{ decision: string, key: string }>} items
 */
export function keepQueued(items) {
  const still = queued(marks, items);
  if (still.length === marks.length) return;
  marks = still;
  keep();
}

/**
 * Mark each decision of `entries` with its mark, in place of one it held.
 * @param {...Marked} entries
 */
export function mark(...entries) {
  marks = entries.reduce(marking, marks);
  keep();
  redraw();
}

/**
 * Take back the mark on `name`, or the last chosen when none is named;
 * whether there was one.
 * @param {string} [name]
 * @returns {boolean}
 */
export function unmark(name) {
  const taken = name ?? marks.at(-1)?.name;
  if (taken === undefined || markOf(taken) === undefined) return false;
  marks = unmarking(marks, taken);
  keep();
  redraw();
  return true;
}

/** The words of each answer, as a mark says it. */
const SAID = { accept: 'accept', reject: 'reject' };

/**
 * A mark as it is drawn everywhere: its answer's glyph in a dashed ring,
 * the preferred option's number for a preference.
 * @param {Mark} mark
 * @returns {HTMLElement}
 */
export function ring(mark) {
  switch (mark.answer) {
    case 'accept': return h('span', { class: 'mring', role: 'img', 'aria-label': `marked ${SAID.accept}`, title: SAID.accept }, '✓');
    case 'reject': return h('span', { class: 'mring', role: 'img', 'aria-label': `marked ${SAID.reject}`, title: SAID.reject }, '×');
    case 'prefer': return h('span', { class: 'mring', role: 'img', 'aria-label': `marked: prefer option ${mark.option}`, title: `prefer option ${mark.option}` }, String(mark.option));
    default: return exhausted(mark);
  }
}

/**
 * The control that sends the marks, `n Submit answers ⇧↵`; nothing while
 * no mark exists.
 * @returns {HTMLElement | null}
 */
export function submitControl() {
  if (marks.length === 0) return null;
  return h('button', { type: 'button', class: 'submit', disabled: sending, 'aria-keyshortcuts': 'Shift+Enter', on: { click: () => { submit(); } } },
    h('b', {}, String(marks.length)), sending ? 'Sending' : 'Submit answers', kbd('⇧↵'));
}

/**
 * Send the marks as one batch, then show Review, where what it wrote is
 * drawn; on a result the marks sent are dropped, a mark chosen meanwhile
 * kept, and every result kept is read again.
 */
export async function submit() {
  if (marks.length === 0 || sending) return;
  sending = true;
  redraw();
  const sent = marks;
  const answer = await send(answers(sent));
  sending = false;
  if (answer.kind === 'result') {
    marks = unsent(marks, sent);
    keep();
    forget();
  }
  last = { answer, changed: answer.kind === 'result' ? changed(sent, answer.result) : [] };
  // What the send wrote is shown on Review.
  const review = href({ place: 'review' });
  if (parse(location.hash).place === 'review') redraw();
  else location.hash = review;
}

/** The words of what an answer wrote. @type {Record<AcceptResult['answered'][number]['outcome'], string>} */
const OUTCOME = {
  accepted: 'accepted',
  removed: 'removed: a proposal rejected',
  restored: 'restored to its accepted text',
  confirmed: 'removal confirmed',
  kept: 'kept: its removal rejected',
};

/** The outcomes that delete the decision's file: no Decision place is left to open. @type {Set<AcceptResult['answered'][number]['outcome']>} */
const GONE_AFTER = new Set(['removed', 'confirmed']);

/** The refusals of a name no file has. @type {Set<AcceptResult['refused'][number]['kind']>} */
const NO_FILE = new Set(['unknown', 'gone']);

/**
 * A row of the Sent list: a link to the Decision place of `name`, or a
 * plain row where `name` is `null`, no file being left to open.
 * @param {string | null} name
 * @param {...(Node | null)} children
 * @returns {HTMLElement}
 */
function door(name, ...children) {
  return name === null ? h('div', { class: 'ql' }, children) : h('a', { class: 'ql', href: href({ place: 'decision', name }) }, children);
}

/**
 * What the last send answered; nothing before any. A refusal is drawn as
 * one, with a reload where the page's token is not the server's; a
 * decision whose text changed since is drawn with the choice marked
 * against its choice now, from `now`, or as gone when `now` has none.
 * @param {(name: string) => string | undefined} now each decision's choice as the page reads it now
 * @returns {HTMLElement | null}
 */
export function lastAnswer(now) {
  if (last === null) return null;
  const { answer } = last;
  if (answer.kind !== 'result') {
    const reload = answer.kind === 'refusal' && answer.refusal.kind === 'token'
      ? h('button', { type: 'button', class: 'pcopy', on: { click: () => { location.reload(); } } }, 'Reload')
      : null;
    return h('section', { class: 'sec sent' }, h('h2', { class: 'sh' }, 'Not sent'), stopped(answer), reload);
  }
  const { result } = answer;
  const onTrust = new Set(result.on_trust);
  const stand = new Set(result.effects_stand);
  const written = result.answered.map((item) => door(GONE_AFTER.has(item.outcome) ? null : item.decision,
    h('span', { class: 'mring done', 'aria-hidden': 'true' }, '✓'),
    h('span', { class: 'tx' }, h('span', { class: 'ch mono' }, visible(item.decision)),
      h('span', { class: 'fd' }, h('span', {}, OUTCOME[item.outcome]), onTrust.has(item.decision) ? h('span', {}, 'on trust') : null,
        stand.has(item.decision) ? h('span', {}, 'what its removal did stands') : null)),
    h('span', { class: 'meta' })));
  const refused = result.refused.filter((item) => item.kind !== 'changed').map((item) => door(NO_FILE.has(item.kind) ? null : item.decision,
    h('span', { class: 'mring', 'aria-hidden': 'true' }, '–'),
    h('span', { class: 'tx' }, h('span', { class: 'ch mono' }, visible(item.decision)), h('span', { class: 'fd' }, item.message)),
    h('span', { class: 'meta mono' }, item.kind)));
  const again = last.changed.map(({ name, choice }) => {
    const choiceNow = now(name);
    return h('a', { class: 'ql', href: href({ place: 'decision', name }) },
      h('span', { class: 'mring again', role: 'img', 'aria-label': 'changed since you read it', title: 'changed since you read it' }, '↻'),
      h('span', { class: 'tx' }, h('span', { class: 'ch' }, choiceNow === undefined ? choice : marked(choice, choiceNow)),
        h('span', { class: 'fd' }, h('span', { class: 'mono' }, visible(name)), choiceNow === undefined ? h('span', {}, 'no longer waits') : null)),
      h('span', { class: 'meta' }));
  });
  return h('section', { class: 'sec sent', 'aria-label': 'What the answers sent wrote' },
    h('h2', { class: 'sh' }, 'Sent'),
    written.length > 0 ? h('div', { class: 'rows' }, written) : null,
    result.preferred.map((preferred) => h('div', { class: 'block' },
      promptBlock(`Option ${preferred.option} of ${visible(preferred.decision)}, for an agent`, preferred.prompt))),
    refused.length > 0 ? h('div', { class: 'rows' }, refused) : null,
    again.length > 0 ? h('div', { class: 'chg' }, h('h3', { class: 'chh again' }, 'Changed since you read'), h('div', { class: 'rows' }, again)) : null);
}
