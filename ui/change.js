// The change under review, as `review` gives it over its default range:
// the work tree against where its branch forked under `tracked`, the
// graph's commits since the last `accept` under `shared`. The page reads
// from it the files the change touched and those with code no decision
// covers, for the tree's dots; the decisions whose code it touched, for
// `~`; a file's hunks, for its gutter; and the accepted decisions it
// changed, for Review. Each is a section of the route, read whole.

/** @import { ReviewResult } from './types/routes.js' */
/** @import { Stop } from './logic/query.js' */
/** @import { Run } from './logic/fold.js' */

import { afterPosition, readAll } from './pages.js';

/** An item of `S`, a section of the review. @template {'files' | 'touched' | 'hunks' | 'accepted_changes'} S @typedef {NonNullable<ReviewResult[S]>['items'][number]} ItemOf */

/** What the tree marks of a file the change touched. @typedef {'written' | 'uncovered' | 'unindexed'} Touch */

/**
 * The items of `section` of the review, every page, in its order, or the
 * answer that is no result.
 * @template {'files' | 'touched' | 'hunks' | 'accepted_changes'} S
 * @param {S} section
 * @param {string} [path] the file of `hunks`
 * @returns {Promise<{ kind: 'result', items: Array<ItemOf<S>>, results: [ReviewResult, ...ReviewResult[]] } | Stop>}
 */
async function itemsOf(section, path) {
  const read = await readAll('/api/review', path === undefined ? { section } : { section, path }, afterPosition);
  if (read.kind !== 'result') return read;
  // The section a page was asked for is the one it holds.
  const items = read.results.flatMap((page) => /** @type {{ items: Array<ItemOf<S>> } | undefined} */ (page[section])?.items ?? []);
  return { kind: 'result', items, results: read.results };
}

/**
 * Each file the change touched, by path: `unindexed` where the coverage
 * lists it as a file the index holds none of, `uncovered` where it lists
 * code of it no decision covers, `written` otherwise.
 * @returns {Promise<Map<string, Touch> | Stop>}
 */
export async function touchedFiles() {
  const [files, coverage] = await Promise.all([itemsOf('files'), readAll('/api/review', { section: 'coverage' }, afterPosition)]);
  if (files.kind !== 'result') return files;
  if (coverage.kind !== 'result') return coverage;
  const listed = coverage.results.flatMap((page) => page.coverage?.files.items ?? []);
  /** @type {Map<string, Touch>} */
  const touches = new Map(listed.map((file) => [file.path, file.unindexed === undefined ? 'uncovered' : 'unindexed']));
  return new Map(files.items.map((file) => [file.path, touches.get(file.path) ?? 'written']));
}

/**
 * The decisions whose code the change touched, by name.
 * @returns {Promise<Set<string> | Stop>}
 */
export async function touchedDecisions() {
  const touched = await itemsOf('touched');
  return touched.kind === 'result' ? new Set(touched.items.map((item) => item.decision)) : touched;
}

/**
 * The hunks of the file at `path` on the change's side after, each with
 * its runs no decision covers; none where the change did not touch it.
 * @param {string} path
 * @returns {Promise<Array<Run & { uncovered: Run[] }> | Stop>}
 */
export async function hunksOf(path) {
  const hunks = await itemsOf('hunks', path);
  return hunks.kind === 'result' ? hunks.items : hunks;
}

/**
 * The accepted decisions the change revised, removed, merged or deleted,
 * each with the command that restores it, every page.
 * @returns {Promise<{ kind: 'result', items: Array<ItemOf<'accepted_changes'>>, results: [ReviewResult, ...ReviewResult[]] } | Stop>}
 */
export function acceptedChanges() {
  return itemsOf('accepted_changes');
}
