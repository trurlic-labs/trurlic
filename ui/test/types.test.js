import { equal, throws } from 'node:assert/strict';
import { test } from 'node:test';

import { typeOf } from '../tools/types.js';

test('an enum is a union of its literals, and an array of objects keeps each key required or optional as stated', () => {
  const schema = {
    type: 'array',
    items: {
      type: 'object',
      properties: { kind: { type: 'string', enum: ['a', 'b'] }, count: { type: 'integer', minimum: 0, description: 'How many.' } },
      required: ['kind'],
    },
  };
  equal(typeOf(schema, '', 'x'), 'Array<{\n  kind: "a" | "b";\n  /** How many. */\n  count?: number;\n}>');
});

test('a oneOf of required keys is a union in which each variant holds its key and forbids the other', () => {
  const schema = {
    type: 'object',
    properties: { anchor: { type: 'string' }, resolved: { type: 'boolean' }, finding: { type: 'string' } },
    required: ['anchor'],
    oneOf: [{ required: ['resolved'] }, { required: ['finding'] }],
  };
  equal(typeOf(schema, '', 'x'),
    '{\n  anchor: string;\n  resolved: boolean;\n  finding?: never;\n} | {\n  anchor: string;\n  resolved?: never;\n  finding: string;\n}');
});

test('a keyword the generator cannot type is refused, naming it', () => {
  throws(() => typeOf({ type: 'string', format: 'date' }, '', 'x'), /`format`/);
});
