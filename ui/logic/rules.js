// What a finding of a rule is about, as the texts the page draws beneath
// it: each field of the finding that holds one, as given; and the line
// that counts what a list of findings leaves out.

/** @import { CheckResult } from '../types/routes.js' */

/** @typedef {CheckResult['rules'][number]['finding']} RuleFinding */

/**
 * The texts `finding` is about: an offence's file and line, the node it
 * names and the judged node whose code names it; an entry that names no
 * node; an undecided name's file and line, the name it writes, the judged
 * node and the cause, or a file whose names are all unknown, the judged
 * node and the cause.
 * @param {RuleFinding} finding
 * @returns {string[]}
 */
export function about(finding) {
  const { offence, entry, undecided } = finding;
  return [
    ...(offence ? [`${offence.file}:${offence.line}`, `names ${offence.named}`, `judged ${offence.node}`] : []),
    ...(entry === undefined ? [] : [entry]),
    ...(undecided ? undecidedAbout(undecided) : []),
  ];
}

/**
 * The texts an undecided name is about, as `check` lists it or as
 * `status` lists the first of a rule.
 * @param {NonNullable<RuleFinding['undecided']>} undecided
 * @returns {string[]}
 */
export function undecidedAbout({ file, line, name, node, cause }) {
  const written = line === undefined || name === undefined ? [file] : [`${file}:${line}`, `writes ${name}`];
  return [...written, `judged ${node}`, cause];
}

/**
 * The line that counts the `omitted` entries a list of a rule's judgment
 * leaves out, its own count; `null` where it leaves none out.
 * @param {number | undefined} omitted
 * @returns {string | null}
 */
export function more(omitted) {
  return omitted ? `${omitted} more: \`trurlic check\` lists every one` : null;
}
