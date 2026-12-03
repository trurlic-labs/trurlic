//! The key of what the owner answers ([`TextKey`]): what a surface shows
//! the owner with a decision and hands back with the answer, so the write
//! refuses an answer to a decision that changed since it was shown.

use std::fmt::{self, Write};

use super::canonical::Emitter;
use crate::store::graph::ProjectState;
use crate::store::model::{Decision, RemovalKind};

/// 128 bits of BLAKE3 over a decision's name and the canonical text of
/// what the owner accepts, its text and its scope: its component, which
/// says whether it asks the owner first, its text and proof, its status,
/// the accepted text a revision keeps, `[removal]` and its anchors; for a
/// merge that waits with its decision still governing, the survivor's key
/// as well, whose text governs the absorbed decision's code once the owner
/// confirms. A merge that stopped its decision folded it then, and its
/// confirmation only deletes the file. Its edges, `origin`
/// and `created` are left out: an edge another session writes while the
/// owner reads changes nothing the owner judges. An anchor repair does
/// change the key: an answer read before it is refused by name, and the
/// owner answers the decision again as it reads now. A remove's heir adds
/// nothing: its text governs its own code, and the edges the confirmation
/// points at it are left out as every edge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct TextKey([u8; 16]);

impl ProjectState {
    /// The key of what the owner answers of `decision`, the file `name`,
    /// a merge's survivor read from this graph.
    #[must_use]
    pub(crate) fn text_key(&self, name: &str, decision: &Decision) -> TextKey {
        let survivor = decision
            .removal
            .as_ref()
            .filter(|removal| !removal.stopped)
            .and_then(|removal| match &removal.kind {
                RemovalKind::Merge { into } => Some((into, self.decision_file(into)?)),
                RemovalKind::Remove { .. } => None,
            });
        let mut hasher = hashed(name, decision);
        if let Some((into, survivor)) = survivor {
            hasher.0.update(&hashed(into, survivor).key().0);
        }
        hasher.key()
    }
}

/// A hasher over `decision`, named `name`, as the owner answers it.
fn hashed(name: &str, decision: &Decision) -> Hasher {
    let mut hasher = Hasher(blake3::Hasher::new());
    // A file name holds no NUL, so the byte ends the name.
    hasher.0.update(name.as_bytes());
    hasher.0.update(&[0]);
    let mut out = Emitter(hasher);
    // Writing to a hasher cannot fail.
    let _ = decision.emit_answered(&mut out, |out| {
        out.array("anchors", &decision.anchors, Emitter::anchor)
    });
    out.0
}

impl TextKey {
    /// The key `text` writes, 32 lowercase hexadecimal digits as
    /// [`fmt::Display`] writes it; `None` for any other text.
    #[must_use]
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let digits = text.as_bytes();
        let lower = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        if digits.len() != 32 || !digits.iter().copied().all(lower) {
            return None;
        }
        let mut key = [0; 16];
        let (pairs, _) = digits.as_chunks::<2>();
        for (byte, pair) in key.iter_mut().zip(pairs) {
            let pair = std::str::from_utf8(pair).ok()?;
            *byte = u8::from_str_radix(pair, 16).ok()?;
        }
        Some(Self(key))
    }
}

impl fmt::Display for TextKey {
    /// 32 lowercase hexadecimal digits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// A sink that hashes the text written to it.
struct Hasher(blake3::Hasher);

impl Hasher {
    fn key(&self) -> TextKey {
        let hash = self.0.finalize();
        let mut key = [0; 16];
        key.copy_from_slice(&hash.as_bytes()[..16]);
        TextKey(key)
    }
}

impl Write for Hasher {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.update(text.as_bytes());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::{Anchor, Removal, Status};
    use crate::store::testing::{empty_state, rule, sample_decision};

    /// The key of `decision` named `sign`, in a graph of nothing else.
    fn key_of(decision: &Decision) -> TextKey {
        empty_state().text_key("sign", decision)
    }

    /// A key reads back from the text it writes, and no other text is a
    /// key: an upper-case digit, a digit short or a sign among them.
    #[test]
    fn a_key_reads_back_from_its_own_digits_alone() {
        let key = key_of(&sample_decision("store"));
        let text = key.to_string();

        assert_eq!(TextKey::parse(&text), Some(key));
        for other in [
            text.to_uppercase(),
            text[1..].to_owned(),
            format!("{text}0"),
            format!("+{}", &text[1..]),
            String::new(),
        ] {
            assert_eq!(TextKey::parse(&other), None, "{other}");
        }
    }

    /// What the owner judges moves the key, where the decision applies
    /// included; its edges, its origin and its creation do not.
    #[test]
    fn the_key_follows_the_answered_text_and_scope_and_nothing_else() {
        let decision = sample_decision("store");
        let key = key_of(&decision);
        let differs = |change: fn(&mut Decision)| {
            let mut changed = decision.clone();
            change(&mut changed);
            key_of(&changed) != key
        };

        assert_ne!(empty_state().text_key("rotate", &decision), key);
        assert!(differs(|d| d.component = "auth".into()));
        assert!(differs(|d| d.choice.push('.')));
        assert!(differs(|d| d.reason.push('.')));
        assert!(differs(|d| d.alternatives.push("Another".into())));
        assert!(differs(|d| d.proof = Some(rule(&["src"], &[]))));
        assert!(differs(|d| d.status = Status::Proposed {
            accepted_text: None
        }));
        assert!(differs(|d| d.removal = Some(Removal {
            origin: None,
            stopped: false,
            kind: RemovalKind::Remove { repoint_to: None },
        })));
        assert!(differs(|d| {
            d.anchors
                .insert(Anchor::new("src/a.rs".into(), None).unwrap());
        }));
        assert!(!differs(|d| {
            d.depends_on.insert("other".into());
        }));
        assert!(!differs(|d| d.origin = Some("another change".into())));
        assert!(!differs(
            |d| d.created = "2030-01-01T00:00:00Z".parse().unwrap()
        ));
        assert_eq!(key.to_string().len(), 32);
    }

    /// A merge that waits is keyed on its survivor too: a revision of the
    /// survivor moves the absorbed decision's key; a remove's heir does not.
    #[test]
    fn a_governing_merge_s_key_covers_its_survivor_and_a_stopped_one_or_a_remove_not() {
        let keys = |kind: RemovalKind, stopped: bool, survivor_choice: &str| {
            let mut state = empty_state();
            let mut absorbed = sample_decision("store");
            absorbed.removal = Some(Removal {
                origin: None,
                stopped,
                kind,
            });
            let mut survivor = sample_decision("store");
            survivor.choice = survivor_choice.into();
            state.place("sign".into(), survivor);
            state.text_key("audit", &absorbed)
        };
        let merge = || RemovalKind::Merge {
            into: "sign".into(),
        };
        let remove = || RemovalKind::Remove {
            repoint_to: Some("sign".into()),
        };

        assert_ne!(keys(merge(), false, "One"), keys(merge(), false, "Two"));
        assert_eq!(keys(merge(), true, "One"), keys(merge(), true, "Two"));
        assert_eq!(keys(remove(), false, "One"), keys(remove(), false, "Two"));
    }
}
