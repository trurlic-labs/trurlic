// The frame every place sits in: the tabs, what waits for the owner's
// answer on Review's, where you are, the walk's stepper, the project's name and the
// keys acting on the place; the one rendering of an answer that is no
// result, a command's refusal or the server's failure, and the line that
// says what a command cut to fit.

/** @import { Answer } from './api.js' */
/** @import { Stop } from './logic/query.js' */

import { byId, h, kbd } from './dom.js';
import { visible } from './logic/names.js';
import { href } from './logic/route.js';

/** @typedef {{ label: string, href?: string }} Crumb */
/** @typedef {[string, string]} Key */
/** @typedef {{ previous: string | null, next: string | null, at: number, of: number }} Walk */

/**
 * Where a place stands in the frame: its tab, where you are, and on a
 * decision of the queue the walk's stepper.
 * @typedef {{ tab: 'review' | 'system', crumbs: Crumb[], step?: Walk }} Where
 */

/**
 * What a place gives: where it stands, its element, the keys acting on
 * it, what a key does there, where `esc` goes, what to do once it is in
 * the page, and what to undo once another view took its place there. The
 * frame shows it only once the view is the one shown, so a slow place
 * never writes over a newer one.
 * @typedef {{ where: Where, node: HTMLElement, keys: Key[], onKey?: (key: string) => boolean, up?: string, mounted?: () => void, unmounted?: () => void }} View
 */

/**
 * Show in the frame where `view` stands, the keys acting on it, and what
 * `status` gives: what waits for the owner's answer on the Review tab and the
 * project's name, neither when it is no result.
 * @param {View} view
 * @param {Answer<'/api/status'>} status
 */
export function showFrame(view, status) {
  setTab(view.where.tab);
  setCrumbs(view.where.crumbs);
  setStep(view.where.step ?? null);
  setKeys(view.keys);
  const count = byId('review-count', HTMLElement);
  count.textContent = status.kind === 'result' ? String(status.result.counts.waiting) : '';
  count.hidden = status.kind !== 'result';
  byId('project', HTMLElement).textContent = status.kind === 'result' ? visible(status.result.project) : '';
}

/**
 * Light the tab of `place`.
 * @param {'review' | 'system'} place
 */
function setTab(place) {
  for (const tab of ['review', 'system']) {
    const link = byId(`tab-${tab}`, HTMLElement);
    link.classList.toggle('on', tab === place);
    if (tab === place) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  }
}

/**
 * Where you are, a step with an `href` a link, the last the place shown.
 * @param {Crumb[]} crumbs
 */
function setCrumbs(crumbs) {
  const steps = crumbs.flatMap((crumb, at) => {
    const last = at === crumbs.length - 1;
    const label = visible(crumb.label);
    const step = crumb.href
      ? h('a', { class: 'cc', href: crumb.href }, label)
      : h('span', { class: 'cc', 'aria-current': last ? 'location' : false }, label);
    return at === 0 ? [step] : [h('span', { class: 'sep', 'aria-hidden': 'true' }, '/'), step];
  });
  byId('crumbs', HTMLElement).replaceChildren(...steps);
}

/**
 * The walk's stepper: the previous and the next decision of the queue and
 * where this one stands in it, or nothing.
 * @param {Walk | null} walk
 */
function setStep(walk) {
  const stepper = byId('step', HTMLElement);
  stepper.hidden = walk === null;
  if (walk === null) {
    stepper.replaceChildren();
    return;
  }
  /** @param {string | null} name @param {string} key @param {string} label */
  const go = (name, key, label) => (name === null
    ? h('span', { class: 'stepgo off' }, kbd(key))
    : h('a', { class: 'stepgo', href: href({ place: 'decision', name }), 'aria-label': label }, kbd(key)));
  stepper.replaceChildren(
    go(walk.previous, 'k', 'The previous decision of the queue'),
    h('span', { class: 'pos' }, h('b', {}, `${walk.at}/${walk.of}`), h('span', {}, 'in the queue')),
    go(walk.next, 'j', 'The next decision of the queue'),
  );
}

/**
 * The keys acting on the place, in the status line and the keys' list.
 * @param {Key[]} keys
 */
function setKeys(keys) {
  /** @type {Key[]} */
  const all = [...keys, ['/', 'go to'], ['\u21e7T', 'theme'], ['?', 'keys']];
  byId('keys', HTMLElement).replaceChildren(...all.map(([key, label]) => h('span', {}, kbd(key), ` ${label}`)));
  byId('keylist', HTMLElement).replaceChildren(...all.map(([key, label]) => h('div', {}, h('dt', {}, kbd(key)), h('dd', {}, label))));
}

/**
 * What a place shows instead of itself when an answer is no result: a
 * refusal as what it says, a failure as the server's line, marked
 * `data-curable` when a later answer may cure it.
 * @param {Stop} answer
 * @returns {HTMLElement}
 */
export function stopped(answer) {
  switch (answer.kind) {
    case 'refusal':
      return h('div', { class: 'stopped', role: 'alert' },
        h('p', { class: 'mono' }, answer.refusal.kind), h('p', {}, answer.refusal.message));
    case 'failure':
      return h('div', { class: 'stopped', role: 'alert', 'data-curable': answer.curable }, h('p', {}, answer.message));
    default:
      return answer;
  }
}

/**
 * The lines that say what a command cut from `results` to fit its
 * budget, one for each cut; nothing when it cut nothing.
 * @param {Array<{ truncated?: Array<{ [key: string]: unknown }> }>} results
 * @returns {HTMLElement | null}
 */
export function cuts(results) {
  const all = results.flatMap((result) => result.truncated ?? []);
  if (all.length === 0) return null;
  return h('ul', { class: 'cuts' }, all.map((cut) => h('li', {},
    `Cut to fit: ${Object.entries(cut).map(([key, value]) => `${key} ${String(value)}`).join(', ')}.`)));
}
