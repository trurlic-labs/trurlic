//! The output of a diff run with `-z --raw`, and with `-p --unified=0`
//! when it compares lines: each file pair as its raw record gives it,
//! modes, blobs, status and paths, with the lines its patch says differ.
//! The raw records come first, each field NUL-terminated, then one empty
//! field and the patch. The patch's sections follow the records' order,
//! and each is matched to its record by the header git prints for that
//! pair, its names quoted as `core.quotePath=true` quotes them, so no name
//! is read back from the patch's text. A record git printed no section for
//! has no content that differs: a file on disk whose stat alone moved. A
//! typechange is two sections under one header, the old file deleted and
//! the new one made.
//!
//! The output is read as git prints it, and only the records, the
//! sections' header lines and the hunk headers are kept: each changed line
//! is read past, counted against its hunk's header and never held, so a
//! diff of a file of any size holds no more than its hunks. What is kept
//! counts against the bound of the reader the output comes through
//! (`process.rs`), each field and line at most [`MAX_KEPT_LINE_BYTES`]; a
//! changed line read past counts against no bound of bytes ([`Source`]),
//! since it is never held. A patch is bounded by its counts instead,
//! [`MAX_DIFF_FILES`] pairs and [`MAX_DIFF_HUNKS`] hunks; raw records
//! alone, of a large commit or import, are bounded by the bytes alone.

use std::io::{BufRead, Read};
use std::ops::Range;

/// The most file pairs one patch is read with: past them the read stops
/// and the call fails. Each holds its record and its paths, about 200
/// bytes beside the paths.
pub(crate) const MAX_DIFF_FILES: usize = 100_000;

/// The most hunks one patch is read with, over all its pairs: past them the
/// read stops and the call fails. Each holds a [`Hunk`], 32 bytes.
pub(crate) const MAX_DIFF_HUNKS: usize = 1_000_000;

/// The most bytes of a field or a line that is kept: a record's field, a
/// path, a section's header line, which names two paths quoted at most
/// four bytes for each of theirs, or a hunk header, whose text after the
/// ranges git cuts at 80 bytes.
const MAX_KEPT_LINE_BYTES: u64 = 64 * 1024;

/// The lines of a file pair that differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lines {
    /// The runs of changed lines, in order, as the hunk headers of a patch
    /// with no context state them; none where only the mode or the path
    /// changed.
    Hunks(Vec<Hunk>),
    /// Every line of each side: git compared the sides as binary data, or
    /// one side is a file git does not track or a path the index holds
    /// unmerged, which no patch compares.
    Whole,
}

/// One run of changed lines: the lines it took from the side before and
/// those it put on the side after, each a range of 1-based line numbers.
/// A side it left alone is the empty range at the line before which the
/// other side's lines would stand on it: `1..1` before its first line, one
/// past its last line after that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub(crate) before: Range<usize>,
    pub(crate) after: Range<usize>,
}

/// One file pair of a diff, as its raw record and its patch give it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Pair {
    /// The mode before and after, as octal digits.
    pub(super) modes: [Vec<u8>; 2],
    /// The blob before and after, all zeros for none or for a file on
    /// disk git did not hash.
    pub(super) ids: [Vec<u8>; 2],
    /// The status letter: `A`, `D`, `M`, `T`, `U` for a path the index
    /// holds unmerged, or `R` for a rename.
    pub(super) status: u8,
    /// The path, or for a rename the path before.
    pub(super) path: Vec<u8>,
    /// The path after a rename.
    pub(super) renamed: Option<Vec<u8>>,
    /// The lines that differ; `None` where the output has no section for
    /// the pair: no content of it differs, or no patch was asked for.
    pub(super) lines: Option<Lines>,
}

/// Why a diff's output was not read whole.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unread {
    /// It is of another shape, was cut short, or failed to read: a child's
    /// stdout keeps that failure for its run to report (`process.rs`), so
    /// the reader drops it.
    Shape,
    /// It is a patch of more than [`MAX_DIFF_FILES`] pairs.
    Files,
    /// It is a patch of more than [`MAX_DIFF_HUNKS`] hunks.
    Hunks,
}

/// A diff's output as its reader takes it: what it keeps, read as a
/// [`BufRead`], and the lines it reads past, which a bound on what a read
/// holds does not count.
pub(super) trait Source: BufRead {
    /// Read past the next line break, which is read too: the bytes read.
    fn skip_line(&mut self) -> std::io::Result<usize> {
        self.skip_until(b'\n')
    }
}

/// The file pairs `output` holds, in git's order, read as git prints them,
/// a `patched` diff's within its counts.
pub(super) fn pairs(output: &mut impl Source, patched: bool) -> Result<Vec<Pair>, Unread> {
    let mut output = Output {
        reader: output,
        ahead: None,
        hunks: 0,
    };
    let mut pairs = Vec::new();
    loop {
        match output.field()? {
            // No patch follows: none was asked for, or no pair has one.
            None => return Ok(pairs),
            // The empty field that ends the raw records.
            Some(field) if field.is_empty() => break,
            Some(_) if patched && pairs.len() == MAX_DIFF_FILES => return Err(Unread::Files),
            Some(field) => pairs.push(output.record(&field)?),
        }
    }
    for pair in &mut pairs {
        pair.lines = output.sections(pair)?;
    }
    match output.line()? {
        None => Ok(pairs),
        Some(_) => Err(Unread::Shape),
    }
}

/// What is left to read of a diff's output: its reader, the line read
/// ahead of a section's end, and the hunks read so far.
struct Output<'r, R> {
    reader: &'r mut R,
    ahead: Option<Vec<u8>>,
    hunks: usize,
}

impl<R: Source> Output<'_, R> {
    /// The bytes up to the next NUL, which is read too; `None` at the end
    /// of the output.
    fn field(&mut self) -> Result<Option<Vec<u8>>, Unread> {
        self.kept(0)
    }

    /// The next line, without its line break; `None` at the end of the
    /// output.
    fn line(&mut self) -> Result<Option<Vec<u8>>, Unread> {
        match self.ahead.take() {
            Some(line) => Ok(Some(line)),
            None => self.kept(b'\n'),
        }
    }

    /// The bytes up to the next `end`, which is read too, kept within
    /// [`MAX_KEPT_LINE_BYTES`]; `None` at the end of the output.
    fn kept(&mut self, end: u8) -> Result<Option<Vec<u8>>, Unread> {
        let mut kept = Vec::new();
        let mut bounded = Read::take(&mut *self.reader, MAX_KEPT_LINE_BYTES + 1);
        let read = bounded.read_until(end, &mut kept);
        match read.map_err(|_| Unread::Shape)? {
            0 => Ok(None),
            _ if kept.last() == Some(&end) => {
                kept.pop();
                Ok(Some(kept))
            }
            // A field or a line past the bound, or the output cut short.
            _ => Err(Unread::Shape),
        }
    }

    /// One raw record, `:<mode> <mode> <blob> <blob> <status>` in `field`,
    /// then its path, then for a rename the path after, each a field of
    /// its own.
    fn record(&mut self, field: &[u8]) -> Result<Pair, Unread> {
        let fields = field.strip_prefix(b":").ok_or(Unread::Shape)?;
        let mut fields = fields.split(|&byte| byte == b' ').map(<[u8]>::to_vec);
        let mut next = || fields.next().ok_or(Unread::Shape);
        let (before, after, old, new, status) = (next()?, next()?, next()?, next()?, next()?);
        if next().is_ok() {
            return Err(Unread::Shape);
        }
        let &status = status.first().ok_or(Unread::Shape)?;
        let path = self.field()?.ok_or(Unread::Shape)?;
        let renamed = match status {
            b'R' => Some(self.field()?.ok_or(Unread::Shape)?),
            _ => None,
        };
        Ok(Pair {
            modes: [before, after],
            ids: [old, new],
            status,
            path,
            renamed,
            lines: None,
        })
    }

    /// What the patch says of `pair`'s lines, its sections read; `None`
    /// for no section.
    fn sections(&mut self, pair: &Pair) -> Result<Option<Lines>, Unread> {
        if pair.status == b'U' {
            // Git names an unmerged path as it is, a line break included.
            let named = [&b"* Unmerged path "[..], &pair.path].concat();
            for expected in named.split(|&byte| byte == b'\n') {
                if self.line()?.as_deref() != Some(expected) {
                    return Err(Unread::Shape);
                }
            }
            return Ok(Some(Lines::Whole));
        }
        let renamed = pair.renamed.as_deref();
        let header = header(&pair.path, renamed.unwrap_or(&pair.path));
        let (mut found, mut binary, mut hunks) = (false, false, Vec::new());
        loop {
            match self.line()? {
                Some(line) if line == header => found = true,
                ahead => {
                    self.ahead = ahead;
                    break;
                }
            }
            while let Some(line) = self.section_line()? {
                if line.starts_with(b"@@ ") {
                    hunks.push(self.hunk(&line)?);
                } else if line.starts_with(b"Binary files ") {
                    binary = true;
                }
            }
        }
        Ok(match (found, binary) {
            (false, _) => None,
            (true, true) => Some(Lines::Whole),
            (true, false) => Some(Lines::Hunks(hunks)),
        })
    }

    /// The next header line of a section; `None` at the end of the output
    /// or at the first line of the next section, which is read ahead. No
    /// header line starts as a section does, each with its own words, and
    /// every changed line is read past by its hunk.
    fn section_line(&mut self) -> Result<Option<Vec<u8>>, Unread> {
        let next = [&b"diff --git "[..], b"* Unmerged path "];
        match self.line()? {
            Some(line) if next.iter().any(|start| line.starts_with(start)) => {
                self.ahead = Some(line);
                Ok(None)
            }
            line => Ok(line),
        }
    }

    /// The hunk of header `line`, its changed lines read past: as many
    /// taken, each `-`, then as many put, each `+`, as it counts, each run
    /// followed by git's note of a last line with no line break where there
    /// is one. A hunk past [`MAX_DIFF_HUNKS`] fails the read.
    fn hunk(&mut self, line: &[u8]) -> Result<Hunk, Unread> {
        let hunk = hunk(line).ok_or(Unread::Shape)?;
        if self.hunks == MAX_DIFF_HUNKS {
            return Err(Unread::Hunks);
        }
        self.hunks += 1;
        for (count, sign) in [(hunk.before.len(), b'-'), (hunk.after.len(), b'+')] {
            for _ in 0..count {
                self.past(sign)?;
            }
            if count > 0 && self.next_byte()? == Some(b'\\') {
                self.past(b'\\')?;
            }
        }
        Ok(hunk)
    }

    /// The first byte of the next line, left unread; `None` at the end of
    /// the output.
    fn next_byte(&mut self) -> Result<Option<u8>, Unread> {
        let buffered = self.reader.fill_buf().map_err(|_| Unread::Shape)?;
        Ok(buffered.first().copied())
    }

    /// The next line, which must start with `sign`, read past unkept: a
    /// line cut short of its line break ends the output.
    fn past(&mut self, sign: u8) -> Result<(), Unread> {
        if self.next_byte()? != Some(sign) {
            return Err(Unread::Shape);
        }
        self.reader
            .skip_line()
            .map(|_| ())
            .map_err(|_| Unread::Shape)
    }
}

/// The first line of a pair's section, `diff --git a/<before> b/<after>`,
/// with git's quoting.
fn header(before: &[u8], after: &[u8]) -> Vec<u8> {
    let mut header = b"diff --git ".to_vec();
    quoted(b"a/", before, &mut header);
    header.push(b' ');
    quoted(b"b/", after, &mut header);
    header
}

/// `prefix` and `path` as git writes a name in a patch's header under
/// `core.quotePath=true`: as they are, or, where any byte needs an escape,
/// in double quotes with each such byte escaped.
fn quoted(prefix: &[u8], path: &[u8], out: &mut Vec<u8>) {
    let name = || prefix.iter().chain(path).copied();
    if name().all(|byte| escape(byte).is_none()) {
        out.extend(name());
        return;
    }
    out.push(b'"');
    for byte in name() {
        match escape(byte) {
            Some(escaped) => out.extend_from_slice(escaped.as_bytes()),
            None => out.push(byte),
        }
    }
    out.push(b'"');
}

/// The escape git writes for `byte` in a quoted name: a letter for the
/// C escapes, the quote and the backslash, three octal digits for every
/// other control byte and every byte past ASCII; `None` for one written as
/// it is.
fn escape(byte: u8) -> Option<String> {
    let letter = match byte {
        0x07 => 'a',
        0x08 => 'b',
        b'\t' => 't',
        b'\n' => 'n',
        0x0b => 'v',
        0x0c => 'f',
        b'\r' => 'r',
        b'"' => '"',
        b'\\' => '\\',
        0x00..=0x1f | 0x7f..=0xff => return Some(format!("\\{byte:03o}")),
        // Every other byte is printable ASCII.
        _ => return None,
    };
    Some(format!("\\{letter}"))
}

/// The hunk of a header `@@ -<start>[,<count>] +<start>[,<count>] @@`,
/// whatever text follows it.
fn hunk(line: &[u8]) -> Option<Hunk> {
    let mut fields = line.split(|&byte| byte == b' ');
    (fields.next()? == b"@@").then_some(())?;
    let before = lines(fields.next()?.strip_prefix(b"-")?)?;
    let after = lines(fields.next()?.strip_prefix(b"+")?)?;
    (fields.next()? == b"@@").then_some(())?;
    Some(Hunk { before, after })
}

/// The line numbers of a hunk's side, `<start>[,<count>]`, a count of one
/// when none is written. A count of zero names the line after which the
/// other side's lines stand, so its range is empty at the line past it.
fn lines(field: &[u8]) -> Option<Range<usize>> {
    let field = std::str::from_utf8(field).ok()?;
    let (start, count) = match field.split_once(',') {
        Some((start, count)) => (start.parse::<usize>().ok()?, count.parse().ok()?),
        None => (field.parse().ok()?, 1),
    };
    Some(match count {
        0 => start.checked_add(1)?..start.checked_add(1)?,
        count => start..start.checked_add(count)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Source for &[u8] {}

    impl<R: Read> Source for std::io::BufReader<R> {}

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";
    const ZERO: &str = "0000000000000000000000000000000000000000";

    fn read(output: &[u8]) -> Result<Vec<Pair>, Unread> {
        pairs(&mut &output[..], true)
    }

    fn hunks(spans: &[(Range<usize>, Range<usize>)]) -> Option<Lines> {
        let hunks = spans.iter().map(|(before, after)| Hunk {
            before: before.clone(),
            after: after.clone(),
        });
        Some(Lines::Hunks(hunks.collect()))
    }

    /// Each section is its record's by the header git prints for it; a
    /// rename's names both paths, one with a space and a line break is
    /// quoted, and a typechange's two sections add up under one header.
    /// A changed line that reads as a header is read past by its hunk.
    #[test]
    fn each_section_is_matched_to_its_record_by_its_quoted_header() {
        let stdout = format!(
            ":100644 100644 {A} {B} M\0a.rs\0\
             :100644 100644 {A} {B} R082\0old.rs\0new a.rs\0\
             :000000 100644 {ZERO} {B} A\0x\ny.rs\0\
             :100644 120000 {A} {B} T\0link.rs\0\0\
             diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n\
             @@ -2 +2 @@ fn f()\n-b\n+B\n@@ -7 +6,0 @@\n--- a/a.rs\n@@ -8,0 +8,2 @@\n\
             +diff --git a/a.rs b/a.rs\n+@@ -1 +1 @@\n\
             diff --git a/old.rs b/new a.rs\nsimilarity index 82%\nrename from old.rs\n\
             rename to new a.rs\n--- a/old.rs\n+++ b/new a.rs\t\n@@ -6,0 +7 @@\n+seven\n\
             diff --git \"a/x\\ny.rs\" \"b/x\\ny.rs\"\nnew file mode 100644\n\
             @@ -0,0 +1 @@\n+n\n\
             diff --git a/link.rs b/link.rs\ndeleted file mode 100644\n@@ -1 +0,0 @@\n-l\n\
             diff --git a/link.rs b/link.rs\nnew file mode 120000\n@@ -0,0 +1 @@\n+a.rs\n\
             \\ No newline at end of file\n"
        );

        let found = read(stdout.as_bytes()).unwrap();

        let lines: Vec<Option<Lines>> = found.iter().map(|pair| pair.lines.clone()).collect();
        assert_eq!(
            lines,
            [
                hunks(&[(2..3, 2..3), (7..8, 7..7), (9..9, 8..10)]),
                hunks(&[(7..7, 7..8)]),
                hunks(&[(1..1, 1..2)]),
                hunks(&[(1..2, 1..1), (1..1, 1..2)]),
            ]
        );
        assert_eq!(found[1].renamed.as_deref(), Some(&b"new a.rs"[..]));
    }

    /// A side a hunk left alone is the empty range at the line before
    /// which the other side's lines would stand on it, on either side: at
    /// the start, between lines and past the last.
    #[test]
    fn a_side_a_hunk_left_alone_is_empty_before_the_line_the_other_s_lines_would_take() {
        let range = |header: &str| {
            let hunk = hunk(header.as_bytes()).unwrap();
            (hunk.before, hunk.after)
        };

        assert_eq!(range("@@ -0,0 +1 @@"), (1..1, 1..2));
        assert_eq!(range("@@ -1,0 +2 @@"), (2..2, 2..3));
        assert_eq!(range("@@ -3,0 +4,2 @@"), (4..4, 4..6));
        assert_eq!(range("@@ -1 +0,0 @@"), (1..2, 1..1));
        assert_eq!(range("@@ -3 +2,0 @@"), (3..4, 3..3));
        assert_eq!(range("@@ -4,2 +3,0 @@"), (4..6, 4..4));
    }

    /// A record with no section has no content that differs; a binary
    /// pair's lines are whole, a change of mode alone has no hunk, and an
    /// unmerged path, named as it is, has whole lines. Records alone, with
    /// no patch, are read with no lines.
    #[test]
    fn a_record_without_a_section_a_binary_pair_and_an_unmerged_path_are_told_apart() {
        let records = format!(
            ":100644 100644 {A} {ZERO} M\0kept.rs\0\
             :100644 100644 {A} {ZERO} M\0bin.dat\0\
             :100644 100755 {A} {A} M\0mode.rs\0\
             :100644 000000 {A} {ZERO} U\0un\nmerged.rs\0"
        );
        let stdout = format!(
            "{records}\0\
             diff --git a/bin.dat b/bin.dat\nindex 1..2 100644\n\
             Binary files a/bin.dat and b/bin.dat differ\n\
             diff --git a/mode.rs b/mode.rs\nold mode 100644\nnew mode 100755\n\
             * Unmerged path un\nmerged.rs\n"
        );

        let found = read(stdout.as_bytes()).unwrap();
        let raw = read(records.as_bytes()).unwrap();

        let lines: Vec<Option<Lines>> = found.iter().map(|pair| pair.lines.clone()).collect();
        assert_eq!(
            lines,
            [
                None,
                Some(Lines::Whole),
                Some(Lines::Hunks(Vec::new())),
                Some(Lines::Whole)
            ]
        );
        assert_eq!(raw.len(), 4);
        assert!(raw.iter().all(|pair| pair.lines.is_none()));
    }

    /// A name with a quote, a backslash, a control byte or a byte past
    /// ASCII is quoted as git quotes it; a space alone is not.
    #[test]
    fn a_name_is_quoted_as_git_quotes_it() {
        let quote = |path: &[u8]| {
            let mut out = Vec::new();
            quoted(b"a/", path, &mut out);
            String::from_utf8(out).unwrap()
        };

        assert_eq!(quote(b"sp ace.rs"), "a/sp ace.rs");
        assert_eq!(quote(b"q\"b\\.rs"), "\"a/q\\\"b\\\\.rs\"");
        assert_eq!(quote(b"t\tr\r\x01\x7f.rs"), "\"a/t\\tr\\r\\001\\177.rs\"");
        assert_eq!(quote(b"\xff\xc3\xa9.rs"), "\"a/\\377\\303\\251.rs\"");
    }

    /// A record cut short, a patch with no empty field before it, a section
    /// no record names, a hunk header of another shape, a hunk with fewer
    /// changed lines than it counts and one with a line of context are each
    /// refused.
    #[test]
    fn output_of_another_shape_is_refused() {
        let record = format!(":100644 100644 {A} {B} M\0a.rs\0");
        let section = "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n-a\n+b\n";
        let shaped = |output: String| read(output.as_bytes()).err();

        assert_eq!(shaped(format!("{record}\0{section}")), None);
        assert_eq!(
            shaped(format!(":100644 100644 {A} {B} M\0a.rs")),
            Some(Unread::Shape)
        );
        assert_eq!(shaped(format!("{record}{section}")), Some(Unread::Shape));
        let other = "diff --git a/b.rs b/b.rs\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(shaped(format!("{record}\0{other}")), Some(Unread::Shape));
        let header = "diff --git a/a.rs b/a.rs\n@@ -x +1 @@\n";
        assert_eq!(shaped(format!("{record}\0{header}")), Some(Unread::Shape));
        let short = "diff --git a/a.rs b/a.rs\n@@ -1,2 +1 @@\n-a\n+b\n";
        assert_eq!(shaped(format!("{record}\0{short}")), Some(Unread::Shape));
        let context = "diff --git a/a.rs b/a.rs\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n";
        assert_eq!(shaped(format!("{record}\0{context}")), Some(Unread::Shape));
        assert_eq!(read(b""), Ok(Vec::new()));
    }

    /// A changed line is read past unkept, however long: a line far past
    /// the bound of a kept line is no refusal.
    #[test]
    fn a_changed_line_of_any_length_is_read_past() {
        let long = usize::try_from(MAX_KEPT_LINE_BYTES).unwrap() * 16;
        let head = format!(":100644 000000 {A} {ZERO} D\0big.txt\0\0");
        let section = "diff --git a/big.txt b/big.txt\ndeleted file mode 100644\n@@ -1 +0,0 @@\n-";
        let body = std::io::repeat(b'x').take(u64::try_from(long).unwrap());
        let tail = &b"\n"[..];
        let mut output = std::io::BufReader::new(
            head.as_bytes()
                .chain(section.as_bytes())
                .chain(body)
                .chain(tail),
        );

        let found = pairs(&mut output, true).unwrap();

        assert_eq!(found[0].lines, hunks(&[(1..2, 1..1)]));
    }

    /// A patch of more pairs, or of more hunks, than it is read with is
    /// refused as such; raw records alone are read whatever their count.
    #[test]
    fn a_diff_past_its_bounds_is_refused() {
        let record = format!(":100644 100644 {A} {B} M\0a.rs\0");
        let files = record.repeat(MAX_DIFF_FILES + 1);
        let section = format!(
            "diff --git a/a.rs b/a.rs\n{}",
            "@@ -1 +1 @@\n-a\n+b\n".repeat(MAX_DIFF_HUNKS + 1)
        );

        assert_eq!(read(files.as_bytes()).err(), Some(Unread::Files));
        let hunks = format!("{record}\0{section}");
        assert_eq!(read(hunks.as_bytes()).err(), Some(Unread::Hunks));
        let raw = pairs(&mut files.as_bytes(), false).map(|pairs| pairs.len());
        assert_eq!(raw, Ok(MAX_DIFF_FILES + 1));
    }
}
