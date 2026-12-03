import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { ask, send, stampAfter } from '../api.js';
import { target } from '../logic/query.js';
import { doorAt, href, parse, upFrom, withoutQuery } from '../logic/route.js';
import { signalOf, stateOf } from '../logic/state.js';
import { afterLevel, afterPosition, afterQueue, afterRules, readAll } from '../pages.js';

/** @import { StatusResult, MapResult, MapFrameQuery } from '../types/routes.js' */
/** @import { Answer } from '../api.js' */
/** @import { Route } from '../logic/route.js' */
/** @import { Stop } from '../logic/query.js' */

// The page's document as the server serves it, its token in its one element.
globalThis.document = /** @type {Document} */ (/** @type {unknown} */ ({ querySelector: () => ({ getAttribute: () => 'f00d' }) }));

test('a target names its arguments by name, one absent left out, the text percent-encoded', () => {
  equal(target('/api/map', {}), '/api/map');
  equal(target('/api/status', { section: 'decision', name: 'a b&c' }), '/api/status?name=a%20b%26c&section=decision');
  equal(target('/api/text', { from_position: 40, file: 'src/a b.rs' }), '/api/text?file=src%2Fa%20b.rs&from_position=40');
});

test('an array is one pair an item in its order, and a boolean its word, as the server types them', () => {
  equal(target('/api/review', { staged: true, paths: ['src/b.rs', 'src/a b.rs'] }),
    '/api/review?paths=src%2Fb.rs&paths=src%2Fa%20b.rs&staged=true');
});

/**
 * A queue page whose counts name `next`, or none.
 * @param {string | undefined} next
 * @returns {StatusResult}
 */
function queuePage(next) {
  const queue = { accepted: 0, asks_first: 0, revised: 0, removals: 0, origins: [] };
  return {
    project: 'p', placement: 'tracked', quality: { limits: 0, refusing: 0, warning: 0 },
    counts: { components: 0, decisions: 0, project_wide: 0, proposed: 0, by_rule: 0, by_test: 0, on_trust: 0, edges: 0, accepted_changes: { revised: 0, removed: 0, merged: 0 }, issues: 0, non_canonical: 0, queue: next === undefined ? queue : { ...queue, next } },
  };
}

/**
 * A level page whose `next` is `next`, or none.
 * @param {string | undefined} next
 * @returns {MapResult}
 */
function levelPage(next) {
  const none = { total: 0, broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 };
  const page = { total: 0, holder: { kind: /** @type {const} */ ('directory') }, decisions: none, children: [] };
  return next === undefined ? page : { ...page, next };
}

test('each paged route is asked after a page from where that page says the next starts, and not after the last', () => {
  deepEqual(afterQueue({ section: 'queue' }, queuePage('d')), { section: 'queue', from: 'd' });
  equal(afterQueue({ section: 'queue' }, queuePage(undefined)), null);
  const rules = { broken: 0, held: 0, undecided: 0, unknown_node: 0 };
  const rulesPage = { ...queuePage(undefined), counts: { ...queuePage(undefined).counts, rules: { ...rules, next: 'e' } } };
  deepEqual(afterRules({ section: 'rules' }, rulesPage), { section: 'rules', from: 'e' });
  equal(afterRules({ section: 'rules' }, { ...rulesPage, counts: { ...rulesPage.counts, rules } }), null);
  equal(afterRules({ section: 'rules' }, queuePage('d')), null, 'the queue\'s cursor is no cursor of the rules');
  deepEqual(afterLevel({ node: 'src' }, levelPage('src/z.rs')), { node: 'src', from: 'src/z.rs' });
  equal(afterLevel({ node: 'src' }, levelPage(undefined)), null);
  /** @type {MapFrameQuery} */
  const frame = { file: 'a.rs' };
  deepEqual(afterPosition(frame, { next: 9 }), { file: 'a.rs', from_position: 9 });
  deepEqual(afterPosition({}, { next: 3 }), { from_position: 3 });
  equal(afterPosition({}, {}), null);
});

/**
 * Answer `fetch` from `pages` in turn, each with the status 200, and
 * count the requests.
 * @param {unknown[]} pages
 * @returns {string[]}
 */
function serve(pages) {
  /** @type {string[]} */
  const asked = [];
  let at = 0;
  globalThis.fetch = async (url) => {
    asked.push(String(url));
    const body = JSON.stringify(pages[at]);
    at += 1;
    return new Response(body, { status: 200 });
  };
  return asked;
}

test('a paged read asks each page once, from where the page before said, and gives every page', async () => {
  const asked = serve([{ next: 1, items: ['a'] }, { next: 2, items: ['b'] }, { items: ['c'] }]);

  const read = await readAll('/api/check', {}, afterPosition);

  deepEqual(asked, ['/api/check', '/api/check?from_position=1', '/api/check?from_position=2']);
  equal(read.kind, 'result');
  equal(read.kind === 'result' ? read.results.length : 0, 3);
});

test('a page that names itself as the next stops the read as a failure', async () => {
  const asked = serve([{ next: 4 }, { next: 4 }, { next: 4 }]);

  const read = await readAll('/api/check', { from_position: 4 }, afterPosition);

  equal(read.kind, 'failure');
  equal(asked.length, 1);
});

test('a cursor that comes back to a page this read asked stops the read as a failure', async () => {
  const asked = serve([{ next: 2 }, { next: 5 }, { next: 2 }, { next: 5 }, { next: 2 }]);

  const read = await readAll('/api/check', {}, afterPosition);

  equal(read.kind, 'failure');
  deepEqual(asked, ['/api/check', '/api/check?from_position=2', '/api/check?from_position=5']);
});

test('a refused page stops the read with its refusal', async () => {
  globalThis.fetch = async () => new Response(JSON.stringify({ error: { kind: 'no_project', message: 'run trurlic init' } }), { status: 422 });

  const read = await readAll('/api/map/frame', { file: 'x.rs' }, afterPosition);

  deepEqual(read, { kind: 'refusal', refusal: { kind: 'no_project', message: 'run trurlic init' } });
});

/**
 * What `answer` is, and for a failure whether a later answer may cure it.
 * @param {Answer<'/api/check'>} answer
 * @returns {{ kind: string, curable?: boolean }}
 */
const shape = (answer) => (answer.kind === 'failure' ? { kind: answer.kind, curable: answer.curable } : { kind: answer.kind });

test('a body cut off before its end is a failure no later answer cures, not a throw', async () => {
  globalThis.fetch = async () => new Response(new ReadableStream({ start: (stream) => stream.error(new Error('reset')) }), { status: 200 });

  deepEqual(shape(await ask('/api/check', {})), { kind: 'failure', curable: false });
});

test('a 200 whose body is not JSON is a failure no later answer cures, not a throw', async () => {
  globalThis.fetch = async () => new Response('<html>', { status: 200 });

  deepEqual(shape(await ask('/api/check', {})), { kind: 'failure', curable: false });
});

test('a 400 and a 500 of the server are failures no later answer cures', async () => {
  for (const status of [400, 500]) {
    globalThis.fetch = async () => new Response('the server says no', { status });

    deepEqual(shape(await ask('/api/check', {})), { kind: 'failure', curable: false });
  }
});

test('no server and a server with every connection taken are failures a later answer may cure', async () => {
  globalThis.fetch = async () => { throw new TypeError('connection refused'); };
  deepEqual(shape(await ask('/api/check', {})), { kind: 'failure', curable: true });

  globalThis.fetch = async () => new Response('busy', { status: 503 });
  deepEqual(shape(await ask('/api/check', {})), { kind: 'failure', curable: true });
});

test('a route is asked and the answers posted with the document\'s token, and the server\'s refusal of the token is a refusal of each', async () => {
  /** @type {Array<RequestInit | undefined>} */
  const sent = [];
  /** @param {number} status @param {string} body */
  const answering = (status, body) => {
    globalThis.fetch = async (_, init) => {
      sent.push(init);
      return new Response(body, { status });
    };
  };
  const body = { answers: [{ name: 'a', key: '0'.repeat(32), answer: /** @type {const} */ ('accept') }] };
  const token = { kind: 'token', message: 'open the address trurlic ui printed' };

  answering(403, JSON.stringify({ error: token }));
  deepEqual(await ask('/api/check', {}), { kind: 'refusal', refusal: token });
  deepEqual(await send(body), { kind: 'refusal', refusal: token });
  answering(405, 'GET alone');
  equal((await send(body)).kind, 'failure');

  const [asked, posted] = sent;
  deepEqual(asked?.headers, { Accept: 'application/json', 'X-Trurlic-Token': 'f00d' });
  equal(posted?.method, 'POST');
  deepEqual(posted?.headers, { Accept: 'application/json', 'X-Trurlic-Token': 'f00d', 'Content-Type': 'application/json' });
  equal(posted?.body, JSON.stringify(body));
});

/** A route of each place. @type {Record<Route['place'], Route>} */
const ROUTES = {
  review: { place: 'review' },
  decision: { place: 'decision', name: 'a b%/c' },
  system: { place: 'system', node: null },
  decisions: { place: 'decisions', node: 'src/a b' },
  file: { place: 'file', file: 'src/a b%.rs', line: 12, changes: false },
};

test('every route is read back from its hash', () => {
  /** @type {Route[]} */
  const changes = [{ place: 'file', file: 'src/a.rs', line: 3, changes: true }, { place: 'file', file: 'src/a.rs', line: null, changes: true }];
  for (const route of [...Object.values(ROUTES), ...changes]) deepEqual(parse(href(route)), route);
});

test('the address bar is left without the launch address\'s token, the place its hash names kept', () => {
  equal(withoutQuery({ pathname: '/', search: '?token=0f', hash: '' }), '/');
  equal(withoutQuery({ pathname: '/', search: '?token=0f', hash: '#/decision/a%20b' }), '/#/decision/a%20b');
  equal(withoutQuery({ pathname: '/', search: '', hash: '#/review' }), null);
});

test('a hash of no place, a malformed escape or a decision or a file with no name is Review', () => {
  for (const hash of ['#/nowhere/x', '#/file/%E0%A4%A', '#/decision', '#/file/']) deepEqual(parse(hash), { place: 'review' });
});

test('a decision is drawn by the first of its marks in the design\'s order, an accepted one marked only where it is broken or does not resolve', () => {
  const marks = (/** @type {'proposed' | 'accepted'} */ status, asks_first = false, revised = false, anchors_not_resolving = 0, broken = false) => ({
    status, asks_first, revised, anchors_not_resolving, entries_not_resolving: 0, broken,
  });
  deepEqual([
    stateOf(marks('proposed', true, true, 1, true)),
    stateOf(marks('proposed', true, true, 1)),
    stateOf(marks('proposed', true, true)),
    stateOf(marks('proposed', false, true)),
    stateOf(marks('proposed')),
    stateOf(marks('accepted', true, true)),
    stateOf(marks('accepted', false, false, 2)),
    stateOf(marks('accepted', false, false, 2, true)),
  ], ['broken', 'unres', 'ask', 'rev', 'prop', 'acc', 'unres', 'broken']);
});

test('an accepted decision whose rule has an entry that names no node does not resolve, its anchors all resolving', () => {
  const marks = { status: /** @type {const} */ ('accepted'), asks_first: false, revised: false, anchors_not_resolving: 0, entries_not_resolving: 1, broken: false };
  equal(stateOf(marks), 'unres');
});

test('a node signals the first state its counts give, or nothing when nothing waits', () => {
  deepEqual(signalOf({ broken: 0, proposed: 4, asks_first: 0, revised: 2, decisions_not_resolving: 0 }), { state: 'rev', count: 2 });
  deepEqual(signalOf({ broken: 0, proposed: 4, asks_first: 1, revised: 2, decisions_not_resolving: 3 }), { state: 'unres', count: 3 });
  deepEqual(signalOf({ broken: 1, proposed: 4, asks_first: 1, revised: 2, decisions_not_resolving: 3 }), { state: 'broken', count: 1 });
  equal(signalOf({ broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 }), null);
});

test('the stamp moves when it changes, when a graph comes where the server refused one, and when one goes; a failure moves nothing', () => {
  const result = (/** @type {string} */ stamp) => /** @type {const} */ ({ kind: 'result', result: { stamp } });
  const refusal = /** @type {const} */ ({ kind: 'refusal', refusal: { kind: 'no_project', message: 'run trurlic init' } });
  const failure = /** @type {const} */ ({ kind: 'failure', message: 'down', curable: true });
  deepEqual(stampAfter(undefined, result('a')), { held: 'a', moved: false });
  deepEqual(stampAfter('a', result('a')), { held: 'a', moved: false });
  deepEqual(stampAfter('a', result('b')), { held: 'b', moved: true });
  deepEqual(stampAfter(undefined, refusal), { held: null, moved: false });
  deepEqual(stampAfter(null, result('a')), { held: 'a', moved: true });
  deepEqual(stampAfter('a', refusal), { held: null, moved: true });
  deepEqual(stampAfter('a', failure), { held: 'a', moved: false });
  deepEqual(stampAfter(null, failure), { held: null, moved: false });
});

test('a crumb and the way up open a node by its kind: a file its place, a directory or a missing node its level', () => {
  const none = { total: 0, broken: 0, proposed: 0, asks_first: 0, revised: 0, decisions_not_resolving: 0 };
  /** @param {string} address @param {'directory' | 'file' | 'missing'} kind */
  const child = (address, kind) => ({ address, kind, decisions: none, edges: { siblings: [], outside: [] } });
  const chain = ['src', 'src/a.rs', 'src/a.rs/sub'];
  const levels = [[child('src', 'directory')], [child('src/a.rs', 'file')], [child('src/a.rs/sub', 'missing')]];
  deepEqual([doorAt(chain, levels, 0), doorAt(chain, levels, 1), doorAt(chain, levels, 2)], ['#/system/src', '#/file/src%2Fa.rs', '#/system/src%2Fa.rs%2Fsub']);
  equal(upFrom(chain, levels), '#/file/src%2Fa.rs');
  equal(upFrom(['src'], levels), '#/system');
  /** @type {Stop} */
  const stop = { kind: 'failure', message: 'down', curable: false };
  equal(doorAt(chain, [stop], 0), null, 'a level not read gives no door');
});
