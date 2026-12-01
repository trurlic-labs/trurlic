// The page's lexical colouring of code: a table of rules per language the
// index reads (Rust, Python, TypeScript and JavaScript, C and C++, TOML),
// read a line at a time with what a line leaves open (a block comment, a
// string) carried to the next. Any other file is plain text. A token is
// a class and its text; the classes are the theme's syntax colours.

/**
 * A token: its class, `null` for plain text, and its text.
 * `k` keyword, `t` type, `f` function or key, `d` the name a definition
 * defines, `s` string, `n` number, `c` comment, `a` attribute, `l` lifetime.
 * @typedef {['k' | 't' | 'f' | 'd' | 's' | 'n' | 'c' | 'a' | 'l' | null, string]} Token
 */

/** What a line leaves open for the next: the text that closes it, its class and whether a backslash escapes. @typedef {{ end: string, cls: 'c' | 's', escape: boolean } | null} Open */

/** @typedef {'rust' | 'python' | 'js' | 'c' | 'toml'} Language */

/**
 * A rule: where it matches, the class of what it matches, and when the
 * match opens a run that a later text closes, that text.
 * @typedef {{ re: RegExp, cls: Token[0] | 'word', open?: (match: RegExpExecArray) => { end: string, cls: 'c' | 's', escape: boolean } }} Rule
 */

/** @typedef {{ rules: Rule[], keywords: Set<string>, types: Set<string>, definers: Set<string> }} Spec */

/** @param {string} source @returns {RegExp} */
const sticky = (source) => new RegExp(source, 'y');

/** @param {string} list @returns {Set<string>} */
const set = (list) => new Set(list.split(' '));

/** @type {Rule} */
const WORD = { re: sticky('[A-Za-z_][A-Za-z0-9_]*'), cls: 'word' };
/** @type {Rule} */
const NUMBER = { re: sticky('\\d[\\d_]*(?:\\.\\d[\\d_]*)?(?:[eE][+-]?\\d+)?[A-Za-z0-9_]*'), cls: 'n' };
/** @type {Rule} */
const SLASH_LINE = { re: sticky('/{2}.*'), cls: 'c' };
/** @type {Rule} */
const HASH_LINE = { re: sticky('#.*'), cls: 'c' };
/** @type {Rule} */
const BLOCK = { re: sticky('/\\*'), cls: 'c', open: () => ({ end: '*/', cls: 'c', escape: false }) };
/** @param {string} quote @returns {Rule} */
const multiline = (quote) => ({ re: sticky(quote), cls: 's', open: () => ({ end: quote, cls: 's', escape: true }) });
/** A string closed on its own line, or running to the line's end. @param {string} quote @returns {Rule} */
const oneLine = (quote) => ({ re: sticky(`${quote}(?:\\\\.|[^\\\\${quote}])*(?:${quote}|$)`), cls: 's' });

/** @type {Record<Language, Spec>} */
const SPECS = {
  rust: {
    rules: [
      SLASH_LINE, BLOCK,
      { re: sticky('b?r(#*)"'), cls: 's', open: (m) => ({ end: `"${m[1] ?? ''}`, cls: 's', escape: false }) },
      { re: sticky('b?"'), cls: 's', open: () => ({ end: '"', cls: 's', escape: true }) },
      { re: sticky("b?'(?:\\\\.|[^\\\\'])'"), cls: 's' },
      { re: sticky("'[A-Za-z_][A-Za-z0-9_]*"), cls: 'l' },
      { re: sticky('#!?\\[[^\\]]*\\]?'), cls: 'a' },
      { re: sticky('[A-Za-z_][A-Za-z0-9_]*!(?!=)'), cls: 'f' },
      NUMBER, WORD,
    ],
    keywords: set('as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type union unsafe use where while'),
    types: set('bool char str u8 u16 u32 u64 u128 usize i8 i16 i32 i64 i128 isize f32 f64 Self'),
    definers: set('fn struct enum trait type union mod const static'),
  },
  python: {
    rules: [
      HASH_LINE,
      { re: sticky('[rRbBuUfF]{0,2}("""|\'\'\')'), cls: 's', open: (m) => ({ end: m[1] ?? '"""', cls: 's', escape: true }) },
      { re: sticky('[rRbBuUfF]{0,2}"(?:\\\\.|[^\\\\"])*(?:"|$)'), cls: 's' },
      { re: sticky("[rRbBuUfF]{0,2}'(?:\\\\.|[^\\\\'])*(?:'|$)"), cls: 's' },
      { re: sticky('@[A-Za-z_][A-Za-z0-9_.]*'), cls: 'a' },
      NUMBER, WORD,
    ],
    keywords: set('False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self'),
    types: set('int float str bytes bool list dict set tuple object type'),
    definers: set('def class'),
  },
  js: {
    rules: [
      SLASH_LINE, BLOCK, multiline('`'), oneLine('"'), oneLine("'"),
      { re: sticky('@[A-Za-z_][A-Za-z0-9_]*'), cls: 'a' },
      NUMBER, { re: sticky('[A-Za-z_$][A-Za-z0-9_$]*'), cls: 'word' },
    ],
    keywords: set('abstract as async await break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace new null of private protected public readonly return satisfies set static super switch this throw true try type typeof undefined var void while with yield'),
    types: set('any boolean never number object string symbol unknown bigint'),
    definers: set('function class interface type enum namespace'),
  },
  c: {
    rules: [
      SLASH_LINE, BLOCK, oneLine('"'),
      { re: sticky("'(?:\\\\.|[^\\\\'])+'"), cls: 's' },
      { re: sticky('#\\s*[A-Za-z_]+'), cls: 'a' },
      NUMBER, WORD,
    ],
    keywords: set('alignas alignof auto break case catch class const constexpr consteval constinit continue co_await co_return co_yield decltype default delete do else enum explicit export extern false final for friend goto if inline mutable namespace new noexcept nullptr operator override private protected public register return sizeof static static_assert struct switch template this throw true try typedef typename union using virtual volatile while'),
    types: set('bool char char8_t char16_t char32_t double float int long short signed unsigned void wchar_t size_t ssize_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t'),
    definers: set('class struct enum union namespace'),
  },
  toml: {
    rules: [
      HASH_LINE,
      { re: sticky('("""|\'\'\')'), cls: 's', open: (m) => ({ end: m[1] ?? '"""', cls: 's', escape: m[1] === '"""' }) },
      oneLine('"'),
      { re: sticky("'[^']*(?:'|$)"), cls: 's' },
      { re: sticky('\\[\\[?[^\\]]*\\]\\]?'), cls: 't' },
      { re: sticky('[A-Za-z0-9_-]+(?=\\s*=)'), cls: 'f' },
      { re: sticky('[+-]?\\d[\\d_:.T+-]*(?:[eE][+-]?\\d+)?'), cls: 'n' },
      WORD,
    ],
    keywords: set('true false inf nan'),
    types: set(''),
    definers: set(''),
  },
};

/** The language of each file suffix the colouring reads. @type {Record<string, Language>} */
const SUFFIXES = {
  rs: 'rust',
  py: 'python', pyi: 'python', pyw: 'python',
  ts: 'js', tsx: 'js', mts: 'js', cts: 'js', js: 'js', jsx: 'js', mjs: 'js', cjs: 'js',
  c: 'c', h: 'c', cc: 'c', cpp: 'c', cxx: 'c', hpp: 'c', hh: 'c',
  toml: 'toml',
};

/**
 * The language of the file at `path`, by its suffix; `null` for a file
 * shown as plain text.
 * @param {string} path
 * @returns {Language | null}
 */
export function languageOf(path) {
  const dot = path.lastIndexOf('.');
  return dot < 0 ? null : SUFFIXES[path.slice(dot + 1).toLowerCase()] ?? null;
}

/**
 * Where in `line`, from `at`, the text `end` closes, past it; -1 when
 * the line does not close it.
 * @param {string} line
 * @param {number} at
 * @param {{ end: string, escape: boolean }} open
 * @returns {number}
 */
function closing(line, at, open) {
  for (let i = at; i <= line.length - open.end.length; i += 1) {
    if (open.escape && line[i] === '\\') i += 1;
    else if (line.startsWith(open.end, i)) return i + open.end.length;
  }
  return -1;
}

/**
 * The tokens of `line` in `language`, with what it leaves open for the
 * next line, `open` being what the line before left open.
 * @param {Language} language
 * @param {string} line
 * @param {Open} open
 * @returns {{ tokens: Token[], open: Open }}
 */
export function tokenize(language, line, open) {
  const spec = SPECS[language];
  /** @type {Token[]} */
  const tokens = [];
  /** @param {Token[0]} cls @param {string} text */
  const push = (cls, text) => {
    const last = tokens[tokens.length - 1];
    if (last && last[0] === cls) last[1] += text;
    else tokens.push([cls, text]);
  };
  let at = 0;
  let previous = '';
  if (open) {
    const end = closing(line, 0, open);
    if (end < 0) return { tokens: [[open.cls, line]], open };
    push(open.cls, line.slice(0, end));
    at = end;
  }
  while (at < line.length) {
    const ruled = match(spec, line, at);
    if (!ruled) {
      const char = line.charAt(at);
      push(null, char);
      if (!/\s/.test(char)) previous = char;
      at += 1;
      continue;
    }
    const [rule, found] = ruled;
    let end = at + found[0].length;
    if (rule.open) {
      const run = rule.open(found);
      const closed = closing(line, end, run);
      if (closed < 0) {
        push(run.cls, line.slice(at));
        return { tokens, open: run };
      }
      end = closed;
    }
    const text = line.slice(at, end);
    push(rule.cls === 'word' ? wordClass(spec, text, line, end, previous) : rule.cls, text);
    previous = text;
    at = end;
  }
  return { tokens, open: null };
}

/**
 * The first rule of `spec` that matches `line` at `at`, with its match.
 * @param {Spec} spec
 * @param {string} line
 * @param {number} at
 * @returns {[Rule, RegExpExecArray] | null}
 */
function match(spec, line, at) {
  for (const rule of spec.rules) {
    rule.re.lastIndex = at;
    const found = rule.re.exec(line);
    if (found && found[0].length > 0) return [rule, found];
  }
  return null;
}

/**
 * The class of the word `word`, which ends at `end` of `line` after the
 * token `previous`: a keyword, the name a definer defines, a function
 * before its call's parenthesis, a type, or plain.
 * @param {Spec} spec
 * @param {string} word
 * @param {string} line
 * @param {number} end
 * @param {string} previous
 * @returns {Token[0]}
 */
function wordClass(spec, word, line, end, previous) {
  if (spec.keywords.has(word)) return 'k';
  if (spec.definers.has(previous)) return 'd';
  if (/^\s*\(/.test(line.slice(end, end + 8))) return 'f';
  if (spec.types.has(word) || /^[A-Z][a-z0-9]\w*$/.test(word)) return 't';
  return null;
}
