//! A word of a command printed for the user to run: pasted into `sh`,
//! `bash` or `zsh`, it is one argument holding exactly its text, whatever
//! the text holds.

/// `text` as one word of a shell: as it is where each character is one no
/// shell splits or expands there, else in single quotes, each `'` in it
/// closed, escaped and opened again. Within single quotes a shell reads
/// every other character as itself.
pub(crate) fn word(text: &str) -> String {
    let plain = |(at, c): (usize, char)| {
        c.is_ascii_alphanumeric()
            || matches!(c, '.' | '_' | '-' | '/' | ',' | ':' | '@' | '+')
            // `=` first is a command's path to `zsh`.
            || (c == '=' && at > 0)
    };
    match !text.is_empty() && text.char_indices().all(plain) {
        true => text.to_owned(),
        false => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// Every word, run through `sh` as an argument of `printf`, comes back
    /// as its text and runs nothing: plain words as they are, and each
    /// that holds a character a shell reads otherwise quoted whole.
    #[test]
    fn a_word_reaches_the_command_as_its_text() {
        let tmp = tempfile::TempDir::new().unwrap();
        let texts = [
            "decisions/plain-name_1.toml",
            "--source=0a1b^",
            "x;touch PWNED",
            "it's a $(touch PWNED) name",
            "`touch PWNED`",
            "=ls",
            "~",
            "a\nb",
            "",
            "*",
        ];
        for text in texts {
            let script = format!("printf '%s' {}", word(text));

            let output = Command::new("sh")
                .args(["-c", &script])
                .current_dir(tmp.path())
                .output()
                .unwrap();

            assert_eq!(String::from_utf8_lossy(&output.stdout), text, "{script}");
            assert!(!tmp.path().join("PWNED").exists(), "{script}");
        }
        assert_eq!(
            word("decisions/plain-name_1.toml"),
            "decisions/plain-name_1.toml"
        );
        assert_eq!(word("--source=0a1b^"), "'--source=0a1b^'");
    }
}
