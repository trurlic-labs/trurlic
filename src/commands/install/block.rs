//! The protocol's block in an instruction file's bytes: written at the end
//! when the file holds none, replaced in place when it holds one, removed
//! on request, and every byte outside it kept. A block is the lines from
//! [`BLOCK_BEGIN`] to [`BLOCK_END`]; a file with markers in any other
//! arrangement is refused, never guessed at.

use super::protocol::{BLOCK_BEGIN, BLOCK_END, block_lines};

/// The byte order mark an editor may put before a UTF-8 file's text.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The markers of a file that holds no one block: their lines, counted
/// from 1, where there is not one begin line before one end line, or
/// neither.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Malformed {
    pub(super) begins: Vec<usize>,
    pub(super) ends: Vec<usize>,
}

/// `file` with the block in it: in place of the one it holds, or after its
/// last line, a line ending added first where the file has none. The block
/// ends its lines as the file's first line does, `\r\n` or `\n`.
pub(super) fn with_block(file: &[u8]) -> Result<Vec<u8>, Malformed> {
    let (bom, text) = split_bom(file);
    let lines: Vec<&[u8]> = text.split_inclusive(|byte| *byte == b'\n').collect();
    let block = block_bytes(line_ending(&lines));
    let mut written = bom.to_vec();
    match placement(&lines)? {
        Some(placement) => written.extend(spliced(&lines, &placement, &block)),
        None => {
            written.extend(text);
            if !text.is_empty() && !text.ends_with(b"\n") {
                written.extend(line_ending(&lines).as_bytes());
            }
            written.extend(block);
        }
    }
    Ok(written)
}

/// `file` without its block, `None` when it holds none.
pub(super) fn without_block(file: &[u8]) -> Result<Option<Vec<u8>>, Malformed> {
    let (bom, text) = split_bom(file);
    let lines: Vec<&[u8]> = text.split_inclusive(|byte| *byte == b'\n').collect();
    let Some(placement) = placement(&lines)? else {
        return Ok(None);
    };
    let mut kept = bom.to_vec();
    kept.extend(spliced(&lines, &placement, &[]));
    Ok(Some(kept))
}

/// The lines, indexed from 0, of a file's one block.
struct Placement {
    begin: usize,
    end: usize,
}

/// Where the block of `lines` lies: `None` with no marker line, refused
/// unless one begin line comes before one end line.
fn placement(lines: &[&[u8]]) -> Result<Option<Placement>, Malformed> {
    let at = |marker: &str| -> Vec<usize> {
        let found = lines.iter().enumerate();
        found
            .filter(|(_, line)| content(line) == marker.as_bytes())
            .map(|(index, _)| index)
            .collect()
    };
    let (begins, ends) = (at(BLOCK_BEGIN), at(BLOCK_END));
    match (begins.as_slice(), ends.as_slice()) {
        ([], []) => Ok(None),
        ([begin], [end]) if begin < end => Ok(Some(Placement {
            begin: *begin,
            end: *end,
        })),
        // Any other count or order: a block cut, doubled or nested.
        _ => Err(Malformed {
            begins: begins.iter().map(|index| index + 1).collect(),
            ends: ends.iter().map(|index| index + 1).collect(),
        }),
    }
}

/// `lines` with those `placement` holds replaced by `block`.
fn spliced(lines: &[&[u8]], placement: &Placement, block: &[u8]) -> Vec<u8> {
    let before = lines.iter().take(placement.begin).copied().flatten();
    let after = lines.iter().skip(placement.end + 1).copied().flatten();
    before.chain(block).chain(after).copied().collect()
}

/// A line without its line ending.
fn content(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The line ending of a file's first line, `\n` for a file of one line
/// or none.
fn line_ending(lines: &[&[u8]]) -> &'static str {
    match lines.first() {
        Some(first) if first.ends_with(b"\r\n") => "\r\n",
        Some(_) | None => "\n",
    }
}

fn block_bytes(line_ending: &str) -> Vec<u8> {
    let lines = block_lines().map(|line| format!("{line}{line_ending}"));
    lines.collect::<String>().into_bytes()
}

/// A file's byte order mark, if it has one, and the text after it.
fn split_bom(file: &[u8]) -> (&[u8], &[u8]) {
    match file.strip_prefix(BOM) {
        Some(text) => (BOM, text),
        None => (&[], file),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn block(line_ending: &str) -> String {
        String::from_utf8(block_bytes(line_ending)).unwrap()
    }

    #[test]
    fn a_file_without_a_final_line_ending_gets_one_before_the_block() {
        let written = with_block(b"# Notes").unwrap();

        assert_eq!(written, format!("# Notes\n{}", block("\n")).into_bytes());
    }

    #[test]
    fn a_stale_block_is_replaced_in_place_and_every_other_line_kept() {
        let stale = format!("before\n{BLOCK_BEGIN}\nold rule\n{BLOCK_END}\nafter\n");

        let written = with_block(stale.as_bytes()).unwrap();

        assert_eq!(
            written,
            format!("before\n{}after\n", block("\n")).into_bytes()
        );
    }

    #[test]
    fn a_crlf_file_gets_a_crlf_block_which_a_second_write_keeps() {
        let first = with_block(b"# Notes\r\n").unwrap();

        let second = with_block(&first).unwrap();

        assert_eq!(first, format!("# Notes\r\n{}", block("\r\n")).into_bytes());
        assert_eq!(second, first);
    }

    #[test]
    fn a_byte_order_mark_stays_before_a_block_that_opens_the_file() {
        let file = [BOM, block("\n").as_bytes()].concat();

        let written = with_block(&file).unwrap();
        let removed = without_block(&file).unwrap();

        assert_eq!(written, file);
        assert_eq!(removed, Some(BOM.to_vec()));
    }

    #[test]
    fn removing_the_block_keeps_every_byte_around_it() {
        let file = format!("before\r\n{}after", block("\n"));

        let removed = without_block(file.as_bytes()).unwrap();

        assert_eq!(removed, Some(b"before\r\nafter".to_vec()));
    }

    #[test]
    fn a_file_without_markers_has_no_block_to_remove() {
        assert_eq!(without_block(b"# Notes\n").unwrap(), None);
    }

    #[test]
    fn markers_in_any_arrangement_but_one_pair_in_order_are_refused() {
        let (b, e) = (BLOCK_BEGIN, BLOCK_END);
        let cases = [
            (format!("{b}\nrule\n"), vec![1], vec![]),
            (format!("rule\n{e}\n"), vec![], vec![2]),
            (format!("{e}\n{b}\n"), vec![2], vec![1]),
            (format!("{b}\n{b}\n{e}\n{e}\n"), vec![1, 2], vec![3, 4]),
            (format!("{b}\n{e}\n{b}\n{e}\n"), vec![1, 3], vec![2, 4]),
        ];
        for (file, begins, ends) in cases {
            let refused = Malformed { begins, ends };

            assert_eq!(with_block(file.as_bytes()), Err(refused), "{file}");
        }
    }

    /// This repository's instruction file holds the block the binary
    /// writes, so a change of the protocol fails here until `trurlic
    /// install claude-code --project` writes it again.
    #[test]
    fn this_repository_s_claude_md_holds_the_current_block() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("CLAUDE.md");
        let file = std::fs::read(&path).unwrap();

        let written = with_block(&file).unwrap();

        assert!(
            written == file,
            "{} holds no current protocol block: run `trurlic install claude-code --project`",
            path.display()
        );
    }
}
