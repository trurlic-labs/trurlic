import { deepEqual, equal } from 'node:assert/strict';
import { test } from 'node:test';

import { languageOf, tokenize } from '../logic/lex.js';

/** @typedef {import('../logic/lex.js').Language} Language */

/**
 * The coloured tokens of `line`, plain text left out.
 * @param {Language} language
 * @param {string} line
 * @returns {Array<[string, string]>}
 */
function coloured(language, line) {
  return tokenize(language, line, null).tokens.flatMap(([cls, text]) => {
    /** @type {Array<[string, string]>} */
    const coloured = cls === null ? [] : [[cls, text]];
    return coloured;
  });
}

test('a file is coloured by its suffix, and one of no language read is plain', () => {
  deepEqual(['a.rs', 'b.PY', 'c.tsx', 'd.mjs', 'e.hpp', 'f.c', 'Cargo.toml', 'README.md', 'Makefile']
    .map(languageOf), ['rust', 'python', 'js', 'js', 'c', 'c', 'toml', null, null]);
});

test('Rust: keywords, the name a definition defines, types, a macro, a lifetime, an attribute, a string', () => {
  deepEqual(coloured('rust', 'pub fn open<\'a>(path: &\'a str) -> Result<Store> { println!("x"); }'), [
    ['k', 'pub'], ['k', 'fn'], ['d', 'open'], ['l', "'a"], ['l', "'a"], ['t', 'str'], ['t', 'Result'],
    ['t', 'Store'], ['f', 'println!'], ['s', '"x"'],
  ]);
  deepEqual(coloured('rust', '#[derive(Debug)] let x = 0x1f; // done'), [['a', '#[derive(Debug)]'], ['k', 'let'], ['n', '0x1f'], ['c', '// done']]);
});

test('Rust: a block comment and a raw string run on to the lines that close them', () => {
  const first = tokenize('rust', 'let s = r#"open', null);
  const second = tokenize('rust', 'still"# ; /* a', first.open);
  const third = tokenize('rust', 'b */ x', second.open);
  deepEqual(first.tokens.at(-1), ['s', 'r#"open']);
  deepEqual(second.tokens[0], ['s', 'still"#']);
  deepEqual(third.tokens[0], ['c', 'b */']);
  equal(third.open, null);
});

test('Python: a decorator, a definer, a triple-quoted string across lines, a comment', () => {
  deepEqual(coloured('python', '@cache'), [['a', '@cache']]);
  deepEqual(coloured('python', 'def load(self): # read'), [['k', 'def'], ['d', 'load'], ['k', 'self'], ['c', '# read']]);
  const open = tokenize('python', 'x = """doc', null).open;
  deepEqual(tokenize('python', 'end""" + 1', open).tokens[0], ['s', 'end"""']);
});

test('TypeScript: a template string across lines, an interface, a type, a call', () => {
  deepEqual(coloured('js', 'export interface Page { total: number }'), [['k', 'export'], ['k', 'interface'], ['d', 'Page'], ['t', 'number']]);
  deepEqual(coloured('js', "const x = load('a') // b"), [['k', 'const'], ['f', 'load'], ['s', "'a'"], ['c', '// b']]);
  const open = tokenize('js', 'const t = `a', null).open;
  deepEqual(tokenize('js', 'b` + 1', open).tokens[0], ['s', 'b`']);
});

test('C and C++: a directive, a type, a class, a character', () => {
  deepEqual(coloured('c', '#include <stdio.h>'), [['a', '#include']]);
  deepEqual(coloured('c', 'class Book { int pages; char c = \'x\'; };'), [['k', 'class'], ['d', 'Book'], ['t', 'int'], ['t', 'char'], ['s', "'x'"]]);
});

test('TOML: a table, a key, a string, a number, a boolean, a comment', () => {
  deepEqual(coloured('toml', '[package]'), [['t', '[package]']]);
  deepEqual(coloured('toml', 'name = "trurlic" # the crate'), [['f', 'name'], ['s', '"trurlic"'], ['c', '# the crate']]);
  deepEqual(coloured('toml', 'max = 3 strict = true'), [['f', 'max'], ['n', '3'], ['f', 'strict'], ['k', 'true']]);
});

test('an escaped quote does not close a string, and a string closed on its line leaves nothing open', () => {
  const lexed = tokenize('js', 'x = "a\\"b" + 1', null);

  deepEqual(lexed.tokens.filter(([cls]) => cls === 's'), [['s', '"a\\"b"']]);
  equal(lexed.open, null);
});

test('a line inside a run left open is the run\'s to its end, and the run stays open', () => {
  const open = tokenize('c', '/* one', null).open;

  const next = tokenize('c', 'still a comment', open);

  deepEqual(next.tokens, [['c', 'still a comment']]);
  deepEqual(next.open, open);
});

test('a Python triple-quoted string closes at its own quotes, and code follows', () => {
  const open = tokenize('python', "x = '''doc", null).open;

  const next = tokenize('python', "end''' if x else y", open);

  deepEqual(next.tokens[0], ['s', "end'''"]);
  equal(next.open, null);
  deepEqual(next.tokens.filter(([cls]) => cls === 'k').map(([, text]) => text), ['if', 'else']);
});

test('a TOML multi-line string runs over lines to its closing quotes', () => {
  const first = tokenize('toml', 'text = """one', null);
  const last = tokenize('toml', 'two""" # done', first.open);

  deepEqual(first.tokens.at(-1), ['s', '"""one']);
  deepEqual(last.tokens, [['s', 'two"""'], [null, ' '], ['c', '# done']]);
  equal(last.open, null);
});

test('a C block comment closes on a later line and code follows', () => {
  const open = tokenize('c', 'int a; /* note', null).open;

  const next = tokenize('c', 'end */ int b;', open);

  deepEqual(next.tokens.filter(([cls]) => cls !== null), [['c', 'end */'], ['t', 'int']]);
});

test('the tokens of a line give the line back', () => {
  const line = 'impl<T: Clone> Store<T> { fn get(&self) -> &T { &self.0 } } // x';
  equal(tokenize('rust', line, null).tokens.map(([, text]) => text).join(''), line);
});
