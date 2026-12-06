// The page: the place the hash names, the keys, the control that sends
// the owner's marks, and the change stamp.
// Each place is a function of its route that reads what it shows and
// gives its view. The stamp is asked every `STAMP_PERIOD` while the tab
// is shown, and never while it is hidden; when it moves, every result
// kept is dropped and the place is read again, as it is when the place
// shown draws a failure a later answer may cure and the server answers
// again; any other failure stays until the stamp moves. The token of the
// address it was opened by leaves the address bar at its load. A reload is
// the refresh, and returns the colours to the system's scheme, which Shift+T
// turns to the other until then. A mark chosen, taken back or sent draws
// the place again. A key the place takes is its own before the page's,
// so a digit on a question prefers an option and does not switch tabs.

/** @import { Held } from './api.js' */
/** @import { Route } from './logic/route.js' */
/** @import { View } from './shell.js' */

import { ask, forget, stampAfter } from './api.js';
import { onChange, submit, submitControl, unmark } from './answers.js';
import { byId } from './dom.js';
import { openGoto } from './goto.js';
import { decision } from './decision.js';
import { file } from './file.js';
import { review } from './review.js';
import { href, parse, withoutQuery } from './logic/route.js';
import { exhausted } from './logic/state.js';
import { showFrame, stopped } from './shell.js';
import { system } from './system.js';

/** How often the change stamp is asked, in milliseconds: the page's one timer. */
const STAMP_PERIOD = 2000;

/**
 * The view of the place `route` names.
 * @param {Route} route
 * @returns {Promise<View>}
 */
function placeOf(route) {
  switch (route.place) {
    case 'review': return review();
    case 'decision': return decision(route.name);
    case 'system':
    case 'decisions': return system(route);
    case 'file': return file(route);
    default: return exhausted(route);
  }
}

/** @type {View | null} */
let shown = null;
let rendering = 0;
let shownHash = '';

/** Show the place the hash names; a later call's view wins over a slower earlier one. */
async function render() {
  const turn = ++rendering;
  const hash = location.hash;
  const stage = byId('stage', HTMLElement);
  const kept = hash === shownHash ? [...stage.querySelectorAll('[data-scroll]')].map((node) => node.scrollTop) : [];
  const route = parse(hash);
  /** @type {Promise<View>} */
  const placed = placeOf(route).catch((error) => ({
    where: { tab: route.place === 'review' || route.place === 'decision' ? 'review' : 'system', crumbs: [] },
    node: stopped({ kind: 'failure', message: `The page failed: ${error instanceof Error ? error.message : String(error)}`, curable: false }),
    keys: [],
  }));
  const [placedView, status] = await Promise.all([placed, ask('/api/status', {})]);
  if (turn !== rendering) return;
  const control = submitControl();
  const own = new Set(placedView.keys.map(([key]) => key));
  /** @type {View} */
  const view = control === null ? placedView : {
    ...placedView,
    keys: [...placedView.keys, ['\u21e7\u21b5', 'send the answers'], ...(own.has('u') ? [] : /** @type {[string, string][]} */ ([['u', 'unmark the last']]))],
  };
  const left = shown;
  shown = view;
  shownHash = hash;
  stage.replaceChildren(view.node);
  left?.unmounted?.();
  byId('submit', HTMLElement).replaceChildren(...(control === null ? [] : [control]));
  showFrame(view, status);
  view.mounted?.();
  stage.querySelectorAll('[data-scroll]').forEach((node, at) => {
    const top = kept[at];
    if (top !== undefined) node.scrollTop = top;
  });
}

/** @type {Held} */
let stamp;
/** @type {ReturnType<typeof setTimeout> | null} */
let timer = null;

/** Ask the stamp, and read the page again when it moved, or when the place shown draws a failure a later answer may cure and the server answers. */
async function poll() {
  timer = null;
  if (document.hidden) return;
  const answer = await ask('/api/stamp', {});
  const after = stampAfter(stamp, answer);
  stamp = after.held;
  if (after.moved) forget();
  if (after.moved || (answer.kind !== 'failure' && byId('stage', HTMLElement).querySelector('[data-curable]'))) {
    render();
  }
  schedule();
}

/** Ask the stamp again in `STAMP_PERIOD`, unless the tab is hidden or an ask waits already. */
function schedule() {
  if (!document.hidden && timer === null) timer = setTimeout(poll, STAMP_PERIOD);
}

document.addEventListener('visibilitychange', () => {
  if (timer !== null) clearTimeout(timer);
  timer = null;
  if (!document.hidden) poll();
});

/**
 * Whether `event` is a key the page takes: none typed into a field, none
 * with a modifier but Shift.
 * @param {KeyboardEvent} event
 * @returns {boolean}
 */
function taken(event) {
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  return !(event.target instanceof Element && event.target.closest('input, textarea, dialog[open]'));
}

/**
 * Show the colour scheme not shown until the page is reloaded: the root's
 * `data-theme`, which the stylesheet reads, its one writer; the system's
 * scheme is read at the first press, as nothing sets the attribute before.
 */
function toggleScheme() {
  const root = document.documentElement;
  const shown = root.dataset.theme ?? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light');
  root.dataset.theme = shown === 'dark' ? 'light' : 'dark';
}

document.addEventListener('keydown', (event) => {
  if (!taken(event)) return;
  const go = (/** @type {string} */ hash) => { location.hash = hash; };
  if (event.key === 'Enter' && event.shiftKey) {
    submit();
    event.preventDefault();
    return;
  }
  if (shown?.onKey?.(event.key)) {
    event.preventDefault();
    return;
  }
  switch (event.key) {
    case '1': go(href({ place: 'review' })); break;
    case '2': go(href({ place: 'system', node: null })); break;
    case '/': openGoto(); break;
    case '?': byId('keyhelp', HTMLDialogElement).showModal(); break;
    case 'b': history.back(); break;
    case 'T': toggleScheme(); break;
    case 'Escape': if (shown?.up) go(shown.up); break;
    case 'u': if (!unmark()) return; break;
    default: return;
  }
  event.preventDefault();
});

// The token of the address `trurlic ui` printed leaves the address bar
// and the history before anything is drawn; the document's cookie opens
// the page again.
const bare = withoutQuery(location);
if (bare !== null) history.replaceState(history.state, '', bare);
byId('goto-open', HTMLElement).addEventListener('click', openGoto);
window.addEventListener('hashchange', render);
onChange(render);
render();
poll();
