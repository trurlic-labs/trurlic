import { equal } from 'node:assert/strict';
import { test } from 'node:test';

import { visible } from '../logic/names.js';

test('a character Unicode says reorders or hides text, or breaks a line, is shown as its code point', () => {
  equal(visible('a\u061Cb\u2060c\u{E0041}d\u202Ee\u2028f\u0007g'), 'a<U+061C>b<U+2060>c<U+E0041>d<U+202E>e<U+2028>f<U+0007>g');
});

test('a name of letters of any script is shown as it is', () => {
  equal(visible('crate:caf\u00e9/\u03bb.rs'), 'crate:caf\u00e9/\u03bb.rs');
});
