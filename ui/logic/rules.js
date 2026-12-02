// What a finding of a rule `check` lists is about, as the texts the page
// draws beneath it: each field of the finding that holds one, as given.

/** @import { CheckResult } from '../types/routes.js' */

/** @typedef {CheckResult['rules'][number]['finding']} RuleFinding */

/**
 * The texts `finding` is about: an offence's file and line, the node it
 * names and the judged node whose code names it; an entry that names no
 * node; each cause of undecided names with its count.
 * @param {RuleFinding} finding
 * @returns {string[]}
 */
export function about(finding) {
  const { offence, entry, undecided } = finding;
  return [
    ...(offence ? [`${offence.file}:${offence.line}`, `names ${offence.named}`, `judged ${offence.node}`] : []),
    ...(entry === undefined ? [] : [entry]),
    ...(undecided ?? []).map((count) => `${count.count} ${count.cause}`),
  ];
}
