import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { chainOf, nameOf } from '../logic/address.js';

test('a node\'s chain is each directory above it from the top level down, its own address last', () => {
  deepEqual(chainOf('src/store/mod.rs'), ['src', 'src/store', 'src/store/mod.rs']);
  deepEqual(chainOf('README.md'), ['README.md']);
  deepEqual(chainOf('.'), []);
});

test('a node\'s name is its address\'s last segment, dots in a name kept', () => {
  equal(nameOf('vendor/tree-sitter'), 'tree-sitter');
  equal(nameOf('.github/ci.yml'), 'ci.yml');
  equal(nameOf('Cargo.toml'), 'Cargo.toml');
  equal(nameOf('.'), '.');
});
