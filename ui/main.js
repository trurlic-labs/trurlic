// The page: the place the hash names, the keys, and the change stamp.
// Each place is a function of its route that reads what it shows and
// gives its view. The stamp is asked every `STAMP_PERIOD` while the tab
// is shown, and never while it is hidden; when it moves, every result
// kept is dropped and the place is read again, as it is when the place
// shown draws a failure a later answer may cure and the server answers
// again; any other failure stays until the stamp moves. A reload is the
// refresh.

/** @import { Held } from './api.js' */
/** @import { Route } from './logic/route.js' */
/** @import { View } from './shell.js' */

import { ask, forget, stampAfter } from './api.js';
import { byId } from './dom.js';
import { openGoto } from './goto.js';
import { decision } from './decision.js';
import { file } from './file.js';
import { review } from './review.js';
import { parse } from './logic/route.js';
import { setProject, setReviewCount, showFrame, stopped } from './shell.js';
import { system } from './system.js';

/** How often the change stamp is asked, in milliseconds: the page's one timer. */
const STAMP_PERIOD = 2000;

/** @type {Record<Route['place'], (route: Route) => Promise<View>>} */
const PLACES = { review, decision, system, decisions: system, file };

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
  /** @type {View} */
  const view = await PLACES[route.place](route).catch((error) => ({
    where: { tab: route.place === 'review' || route.place === 'decision' ? 'review' : 'system', crumbs: [] },
    node: stopped({ kind: 'failure', message: `The page failed: ${error instanceof Error ? error.message : String(error)}`, curable: false }),
    keys: [],
  }));
  if (turn !== rendering) return;
  shown = view;
  shownHash = hash;
  stage.replaceChildren(view.node);
  showFrame(view);
  view.mounted?.();
  stage.querySelectorAll('[data-scroll]').forEach((node, at) => {
    const top = kept[at];
    if (top !== undefined) node.scrollTop = top;
  });
}

/** Read the counts the frame shows: the queue's total and the project's name. */
async function frame() {
  const status = await ask('/api/status', {});
  setReviewCount(status.kind === 'result' ? status.result.counts.proposed : null);
  if (status.kind === 'result') setProject(status.result.project);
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
    frame();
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

document.addEventListener('keydown', (event) => {
  if (!taken(event)) return;
  const go = (/** @type {string} */ hash) => { location.hash = hash; };
  switch (event.key) {
    case '1': go('#/review'); break;
    case '2': go('#/system'); break;
    case '/': openGoto(); break;
    case '?': byId('keyhelp', HTMLDialogElement).showModal(); break;
    case 'b': history.back(); break;
    case 'Escape': if (shown?.up) go(shown.up); break;
    default: if (!shown?.onKey?.(event.key)) return;
  }
  event.preventDefault();
});

byId('goto-open', HTMLElement).addEventListener('click', openGoto);
window.addEventListener('hashchange', render);
frame();
render();
poll();
