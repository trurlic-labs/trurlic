// The types of the routes' JSON, generated from the schemas
// `tests/integration/golden/ui_routes.json` pins: each route's query from
// its `inputSchema`, its result from its `outputSchema`. Run from `ui/`:
// `node tools/types.js` writes `types/routes.d.ts`, `--check` fails when
// the file differs from what the schemas give.
//
// A schema is read by the keywords the routes use and no other: a
// keyword this file does not know fails the run, so a schema it cannot
// state is never typed loosely. `minimum`, `maxLength`, `minLength` and
// `pattern` bound a value and give no type. An object's properties are
// its keys, `additionalProperties` stated `false` or not at all. A
// `oneOf` of objects that each require a key and say nothing else is a
// union in which each variant holds its own key and forbids the others'.

import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

/** @typedef {{ [keyword: string]: unknown }} Schema */

/** The keywords a schema may hold. */
const KNOWN = new Set([
  'type', 'properties', 'required', 'additionalProperties', 'items', 'enum', 'oneOf',
  'description', 'minimum', 'maxLength', 'minLength', 'maxItems', 'minItems', 'pattern',
]);

/** Where the schemas are and where the types go, from `ui/`. */
const SCHEMAS = '../tests/integration/golden/ui_routes.json';
const TYPES = 'types/routes.d.ts';

/**
 * The name a route's types start with: its path after `/api/`, each
 * segment capitalized, `/api/map/frame` as `MapFrame`.
 * @param {string} path
 * @returns {string}
 */
export function baseName(path) {
  const segments = path.replace(/^\/api\//, '').split('/');
  return segments.map((segment) => segment.charAt(0).toUpperCase() + segment.slice(1)).join('');
}

/**
 * `schema`'s keywords, refused when one is unknown.
 * @param {unknown} schema
 * @param {string} at where the schema is, for the refusal
 * @returns {Schema}
 */
function checked(schema, at) {
  if (typeof schema !== 'object' || schema === null || Array.isArray(schema)) {
    throw new Error(`${at}: a schema is an object`);
  }
  for (const keyword of Object.keys(schema)) {
    if (!KNOWN.has(keyword)) throw new Error(`${at}: the keyword \`${keyword}\` has no type here`);
  }
  // An object, checked above, is a map of keywords.
  return /** @type {Schema} */ (schema);
}

/**
 * The strings of `value`, an array of them.
 * @param {unknown} value
 * @param {string} at
 * @returns {string[]}
 */
function strings(value, at) {
  if (!Array.isArray(value) || value.some((item) => typeof item !== 'string')) {
    throw new Error(`${at}: expected a list of strings`);
  }
  return value;
}

/**
 * A JSDoc comment of `description`, at `indent`.
 * @param {unknown} description
 * @param {string} indent
 * @returns {string}
 */
function comment(description, indent) {
  if (typeof description !== 'string') return '';
  return `${indent}/** ${description.replaceAll('*/', '*\\/')} */\n`;
}

/**
 * The TypeScript type of `schema`, its lines after the first at `indent`.
 * @param {unknown} raw
 * @param {string} indent
 * @param {string} at
 * @returns {string}
 */
export function typeOf(raw, indent, at) {
  const schema = checked(raw, at);
  if (schema.enum !== undefined) {
    return strings(schema.enum, `${at}.enum`).map((value) => JSON.stringify(value)).join(' | ');
  }
  switch (schema.type) {
    case 'string': return 'string';
    case 'integer':
    case 'number': return 'number';
    case 'boolean': return 'boolean';
    case 'array': return `Array<${typeOf(schema.items, indent, `${at}.items`)}>`;
    case 'object': return objectOf(schema, indent, at);
    default: throw new Error(`${at}: the type ${JSON.stringify(schema.type)} has no type here`);
  }
}

/**
 * The type of an object `schema`: its properties, or each variant of its
 * `oneOf`, or any key with a value of no stated type.
 * @param {Schema} schema
 * @param {string} indent
 * @param {string} at
 * @returns {string}
 */
function objectOf(schema, indent, at) {
  if (schema.additionalProperties !== undefined && schema.additionalProperties !== false) {
    throw new Error(`${at}: additionalProperties other than false has no type here`);
  }
  const properties = schema.properties;
  if (properties === undefined) return '{ [key: string]: unknown }';
  if (typeof properties !== 'object' || properties === null || Array.isArray(properties)) {
    throw new Error(`${at}.properties: expected an object`);
  }
  const required = new Set(strings(schema.required ?? [], `${at}.required`));
  if (schema.oneOf === undefined) return members(properties, required, new Set(), indent, at);
  if (!Array.isArray(schema.oneOf)) throw new Error(`${at}.oneOf: expected a list`);
  const variants = schema.oneOf.map((variant, n) => {
    const own = checked(variant, `${at}.oneOf[${n}]`);
    const said = Object.keys(own).filter((keyword) => keyword !== 'required');
    if (said.length > 0) throw new Error(`${at}.oneOf[${n}]: the keyword \`${said[0]}\` has no type here`);
    return new Set(strings(own.required, `${at}.oneOf[${n}].required`));
  });
  const union = variants.map((own) => {
    const others = new Set(variants.flatMap((other) => (other === own ? [] : [...other])));
    const forbidden = new Set([...others].filter((key) => !own.has(key)));
    return members(properties, new Set([...required, ...own]), forbidden, indent, at);
  });
  return union.join(' | ');
}

/**
 * An object type of `properties`, those of `required` required and those
 * of `forbidden` absent.
 * @param {object} properties
 * @param {Set<string>} required
 * @param {Set<string>} forbidden
 * @param {string} indent
 * @param {string} at
 * @returns {string}
 */
function members(properties, required, forbidden, indent, at) {
  const inner = `${indent}  `;
  const lines = Object.entries(properties).map(([key, value]) => {
    const name = /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(key) ? key : JSON.stringify(key);
    if (forbidden.has(key)) return `${inner}${name}?: never;\n`;
    const description = checked(value, `${at}.${key}`).description;
    const optional = required.has(key) ? '' : '?';
    const type = typeOf(value, inner, `${at}.${key}`);
    return `${comment(description, inner)}${inner}${name}${optional}: ${type};\n`;
  });
  return `{\n${lines.join('')}${indent}}`;
}

/**
 * The declarations of every route of `routes`, by path: its query and
 * result types, and `Routes`, each path's pair.
 * @param {{ [path: string]: { inputSchema: unknown, outputSchema: unknown } }} routes
 * @returns {string}
 */
export function generate(routes) {
  const head = '// Generated by `node tools/types.js` from tests/integration/golden/ui_routes.json.\n'
    + '// Do not edit: change the schemas and run it again.\n';
  const declared = Object.entries(routes).map(([path, { inputSchema, outputSchema }]) => {
    const name = baseName(path);
    const query = typeOf(inputSchema, '', `${path} inputSchema`);
    const result = typeOf(outputSchema, '', `${path} outputSchema`);
    return `\n/** The query of \`${path}\`. */\nexport type ${name}Query = ${query};\n`
      + `\n/** What \`${path}\` answers. */\nexport type ${name}Result = ${result};\n`;
  });
  const pairs = Object.keys(routes).map((path) => {
    const name = baseName(path);
    return `  ${JSON.stringify(path)}: { query: ${name}Query; result: ${name}Result };\n`;
  });
  return `${head}${declared.join('')}\n/** Each route, by path. */\nexport interface Routes {\n${pairs.join('')}}\n`;
}

/** Write the types, or with `--check` compare them. */
function main() {
  const routes = JSON.parse(readFileSync(SCHEMAS, 'utf8'));
  const types = generate(routes);
  if (!process.argv.includes('--check')) {
    writeFileSync(TYPES, types);
    return;
  }
  if (readFileSync(TYPES, 'utf8') !== types) {
    process.stderr.write(`${TYPES} differs from ${SCHEMAS}: run \`node tools/types.js\` in ui/\n`);
    process.exitCode = 1;
  }
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) main();
