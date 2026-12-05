import { deepEqual } from 'node:assert/strict';
import { test } from 'node:test';

import { answers, changed, marking, queued, restored, unmarking, unsent } from '../logic/marks.js';

/** @import { Marked } from '../logic/marks.js' */
/** @import { AcceptResult } from '../types/routes.js' */

/** @type {Marked} */
const first = { name: 'a', key: '1'.repeat(32), choice: 'A', mark: { answer: 'accept' } };
/** @type {Marked} */
const second = { name: 'b', key: '2'.repeat(32), choice: 'B', mark: { answer: 'prefer', option: 2 } };

test('a decision holds one mark, the last chosen, and it goes last', () => {
  /** @type {Marked} */
  const again = { ...first, mark: { answer: 'reject' } };

  deepEqual(marking(marking([first], second), again), [second, again]);
});

test('a mark taken back leaves the others in their order', () => {
  deepEqual(unmarking([first, second], 'a'), [second]);
  deepEqual(unmarking([first, second], 'c'), [first, second]);
});

test('the answers sent carry each key, and an option on a preference alone', () => {
  deepEqual(answers([first, second]), {
    answers: [
      { name: 'a', key: first.key, answer: 'accept' },
      { name: 'b', key: second.key, answer: 'prefer', option: 2 },
    ],
  });
});

test('what comes back as changed is each mark refused as changed, with the choice marked, and no other refusal', () => {
  /** @type {AcceptResult} */
  const result = {
    answered: [], dropped_edges: 0, effects_stand: [], on_trust: [], preferred: [], unanswered: [],
    refused: [
      { decision: 'b', kind: 'changed', message: '' },
      { decision: 'a', kind: 'unresolved', message: '' },
      { decision: 'c', kind: 'changed', message: '' },
    ],
  };

  deepEqual(changed([first, second], result), [{ name: 'b', choice: 'B' }]);
});

test('marks kept across a reload read back as written, and nothing that is no mark is read as one', () => {
  deepEqual(restored(JSON.stringify([first, second])), [first, second]);
  deepEqual(restored(null), []);
  deepEqual(restored('{not json'), []);
  deepEqual(restored('{"name": "a"}'), []);
  deepEqual(restored(JSON.stringify([
    { ...first, key: 'ABC' },
    { ...first, mark: { answer: 'prefer', option: 0 } },
    { ...first, mark: { answer: 'prefer' } },
    { ...first, mark: { answer: 'maybe' } },
    { ...second, choice: 3 },
    first,
  ])), [first]);
  deepEqual(restored(JSON.stringify([first, { ...first, mark: { answer: 'reject' } }])), [{ ...first, mark: { answer: 'reject' } }], 'a name twice keeps its last');
});

test('a mark the queue no longer holds by its decision and key is dropped', () => {
  const items = [{ decision: 'a', key: first.key }, { decision: 'b', key: '3'.repeat(32) }, { decision: 'c', key: '4'.repeat(32) }];

  deepEqual(queued([first, second], items), [first], 'b changed since it was marked');
  deepEqual(queued([first, second], []), [], 'nothing waits');
});

test('a send drops the marks it sent and keeps one chosen while it waited', () => {
  /** @type {Marked} */
  const instead = { ...first, mark: { answer: 'reject' } };
  /** @type {Marked} */
  const third = { name: 'c', key: '3'.repeat(32), choice: 'C', mark: { answer: 'accept' } };
  const sent = [first, second];
  const meanwhile = marking(marking(sent, instead), third);

  deepEqual(unsent(meanwhile, sent), [instead, third]);
  deepEqual(unsent(sent, sent), []);
});
