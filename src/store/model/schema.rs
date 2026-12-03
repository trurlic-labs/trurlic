//! The files of a store in format 0.6, as types.
//!
//! A node's name is its file stem; no file holds it. The one edge is a
//! decision's `depends_on`, in the file of its source. Every type refuses a
//! key it does not know, and a
//! value the type cannot hold (a status its fields contradict, an anchor
//! path that leaves the code root) fails the read of its file. Node files
//! are written only in the canonical form of `canonical.rs`.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;

use super::limits::MAX_ANCHOR_SYMBOL_BYTES;
use super::ownership::Ownership;
use super::path::{Character, PathFault, path_fault};
use super::proof::{Proof, ProofFault, Proofs};
use super::quality::Quality;
use super::text::hidden_character;
use super::time::Timestamp;
use super::version::FormatVersion;

// -- project.toml ------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Project {
    pub(in crate::store) format_version: FormatVersion,
    pub(crate) name: String,
    pub(crate) placement: Placement,
    /// The write rules beyond the built-in ones; absent means none.
    #[serde(default)]
    pub(crate) quality: Quality,
    /// Which decisions ask the owner first; absent means the project-wide
    /// ones.
    #[serde(default)]
    pub(crate) ownership: Ownership,
}

/// Where the graph is versioned: in the project's git, or out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// The project's git versions `.trurlic/`; every worktree has its own.
    Tracked,
    /// `.trurlic/` stays out of the project's git.
    Shared,
}

impl Placement {
    pub(crate) const ALL: [Self; 2] = [Self::Tracked, Self::Shared];

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Tracked => "tracked",
            Self::Shared => "shared",
        }
    }
}

// -- components/<name>.toml --------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub(crate) description: String,
}

// -- decisions/<name>.toml ---------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "DecisionFields")]
pub struct Decision {
    /// A component's name, or [`PROJECT_COMPONENT`] for a project-wide rule.
    pub(crate) component: String,
    pub(crate) choice: String,
    pub(crate) reason: String,
    pub(crate) alternatives: Vec<String>,
    pub(crate) status: Status,
    /// The change that last wrote the decision's text, as its writer named
    /// it.
    pub(crate) origin: Option<String>,
    pub(crate) created: Timestamp,
    pub anchors: BTreeSet<Anchor>,
    pub(crate) depends_on: BTreeSet<String>,
    /// What holds the decision beyond its text; text of the decision, as
    /// its choice is.
    pub(crate) proof: Option<Proof>,
}

impl Decision {
    /// Which of its proofs binds the decision and which is only proposed.
    /// A proposed revision keeps the proof the owner accepted, and that
    /// one governs until the owner answers: a decision whose text or
    /// accepted text holds a rule asks the owner first.
    #[must_use]
    pub(crate) fn proofs(&self) -> Proofs<'_> {
        match &self.status {
            Status::Proposed {
                accepted_text: Some(accepted),
            } => Proofs {
                governing: accepted.proof.as_ref(),
                proposed: self
                    .proof
                    .as_ref()
                    .filter(|&proof| accepted.proof.as_ref() != Some(proof)),
            },
            Status::Proposed {
                accepted_text: None,
            }
            | Status::Accepted { .. } => Proofs {
                governing: self.proof.as_ref(),
                proposed: None,
            },
        }
    }
}

/// Whether the owner has accepted a decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Status {
    /// `accepted_text` is the text the owner accepted, kept while a
    /// revision of an accepted decision waits for the owner.
    Proposed { accepted_text: Option<AcceptedText> },
    /// `via` is how the owner accepted it; `None` for a decision accepted
    /// before acceptance was recorded.
    Accepted { via: Option<AcceptedVia> },
}

impl Status {
    #[must_use]
    pub(crate) const fn kind(&self) -> StatusName {
        match self {
            Self::Proposed { .. } => StatusName::Proposed,
            Self::Accepted { .. } => StatusName::Accepted,
        }
    }

    #[must_use]
    pub(crate) const fn name(&self) -> &'static str {
        self.kind().as_str()
    }

    /// Whether the decision is a proposed revision of an accepted one,
    /// which keeps the text the owner accepted.
    #[must_use]
    pub(crate) const fn is_revision(&self) -> bool {
        match self {
            Self::Proposed { accepted_text } => accepted_text.is_some(),
            Self::Accepted { .. } => false,
        }
    }

    /// Whether the owner accepted the decision once: an accepted one, or a
    /// proposed revision of one. The accepted text keeps no anchors, so all
    /// of a revision's anchors, one the revising op added included, are
    /// judged as the accepted decision's.
    #[must_use]
    pub(crate) const fn ever_accepted(&self) -> bool {
        match self {
            Self::Accepted { .. }
            | Self::Proposed {
                accepted_text: Some(_),
            } => true,
            Self::Proposed {
                accepted_text: None,
            } => false,
        }
    }
}

/// A [`Status`] without its fields: what the `status` key of a decision
/// file names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StatusName {
    Proposed,
    Accepted,
}

impl StatusName {
    pub(crate) const ALL: [Self; 2] = [Self::Proposed, Self::Accepted];

    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Accepted => "accepted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AcceptedVia {
    /// The owner answered a form the MCP client showed.
    Elicitation,
    /// The owner accepted it on a terminal.
    Cli,
}

impl AcceptedVia {
    #[must_use]
    pub(in crate::store) const fn as_str(self) -> &'static str {
        match self {
            Self::Elicitation => "elicitation",
            Self::Cli => "cli",
        }
    }
}

/// The text of an accepted decision whose revision is proposed, and how
/// the owner accepted it: a revision back to this text accepts the decision
/// again as it was accepted.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptedText {
    pub(crate) choice: String,
    pub(crate) reason: String,
    #[serde(default)]
    pub(crate) alternatives: Vec<String>,
    /// The accepted decision's `accepted_via`.
    #[serde(rename = "accepted_via")]
    pub(crate) via: Option<AcceptedVia>,
    pub(crate) proof: Option<Proof>,
}

/// A decision file as TOML states it, before its status is read.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecisionFields {
    component: String,
    choice: String,
    reason: String,
    #[serde(default)]
    alternatives: Vec<String>,
    status: StatusName,
    accepted_via: Option<AcceptedVia>,
    accepted_text: Option<AcceptedText>,
    origin: Option<String>,
    created: Timestamp,
    #[serde(default)]
    anchors: BTreeSet<Anchor>,
    #[serde(default)]
    depends_on: BTreeSet<String>,
    proof: Option<Proof>,
}

/// A status its fields contradict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFault {
    /// `accepted_via` on a proposed decision.
    ProposedWithVia,
    /// `accepted_text` on an accepted decision.
    AcceptedWithText,
}

impl fmt::Display for StatusFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ProposedWithVia => {
                "`accepted_via` is set, but `status` is \"proposed\": only an accepted \
                 decision states how it was accepted"
            }
            Self::AcceptedWithText => {
                "`accepted_text` is set, but `status` is \"accepted\": it holds the \
                 accepted text only while a revision is proposed"
            }
        })
    }
}

impl TryFrom<DecisionFields> for Decision {
    type Error = StatusFault;

    fn try_from(fields: DecisionFields) -> Result<Self, StatusFault> {
        let status = match (fields.status, fields.accepted_via, fields.accepted_text) {
            (StatusName::Proposed, Some(_), _) => return Err(StatusFault::ProposedWithVia),
            (StatusName::Accepted, _, Some(_)) => return Err(StatusFault::AcceptedWithText),
            (StatusName::Proposed, None, accepted_text) => Status::Proposed { accepted_text },
            (StatusName::Accepted, via, None) => Status::Accepted { via },
        };
        Ok(Self {
            component: fields.component,
            choice: fields.choice,
            reason: fields.reason,
            alternatives: fields.alternatives,
            status,
            origin: fields.origin,
            created: fields.created,
            anchors: fields.anchors,
            depends_on: fields.depends_on,
            proof: fields.proof,
        })
    }
}

// -- anchors -----------------------------------------------------------------

/// Where a decision applies in the code: a file or a directory, relative to
/// the code root, and optionally a symbol in it. An anchor always holds a
/// path in its one spelling, so two anchors are equal exactly when they name
/// the same place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "AnchorFields")]
pub struct Anchor {
    file: String,
    /// Empty for an anchor with no symbol: the grammar refuses an empty
    /// symbol, so a [`Test`] reads its own without a branch. Empty orders
    /// first, as `None` would.
    symbol: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorFields {
    file: String,
    symbol: Option<String>,
}

impl TryFrom<AnchorFields> for Anchor {
    type Error = AnchorFault;

    fn try_from(fields: AnchorFields) -> Result<Self, AnchorFault> {
        Self::new(fields.file, fields.symbol)
    }
}

impl Anchor {
    /// `file`, `/`-separated and relative to the code root, refused when it
    /// could name a place outside the root or name one place two ways.
    pub(crate) fn new(file: String, symbol: Option<String>) -> Result<Self, AnchorFault> {
        path_fault(&file).map_or(Ok(()), |fault| Err(AnchorFault::Path(fault)))?;
        if let Some(symbol) = &symbol {
            symbol_fault(symbol).map_or(Ok(()), Err)?;
        }
        let symbol = symbol.unwrap_or_default();
        Ok(Self { file, symbol })
    }

    #[must_use]
    pub fn file(&self) -> &str {
        &self.file
    }

    #[must_use]
    pub(crate) fn symbol(&self) -> Option<&str> {
        (!self.symbol.is_empty()).then_some(self.symbol.as_str())
    }

    /// How this anchor reaches `path`, a file or a directory in an
    /// anchor's spelling, compared by whole segments: `None` when it names
    /// another place or one under `path`. An anchor on a directory above
    /// reaches it whatever its symbol, which `check` finds malformed.
    #[must_use]
    pub(crate) fn reach(&self, path: &str) -> Option<Reach> {
        let rest = path.strip_prefix(self.file.as_str())?;
        if rest.is_empty() {
            return Some(match self.symbol() {
                Some(_) => Reach::Symbol,
                None => Reach::File,
            });
        }
        rest.starts_with('/').then(|| Reach::Directory {
            levels: rest.matches('/').count(),
        })
    }
}

/// The test a proof names: an anchor that names a symbol, which the
/// judgement borrows as it borrows every anchor. Only [`Test::of`] builds
/// one, so its anchor always names a symbol.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Test(Anchor);

impl Test {
    /// `anchor` as a test, or the fault when it names no symbol.
    pub(crate) fn of(anchor: Anchor) -> Result<Self, ProofFault> {
        anchor.symbol().ok_or(ProofFault::NoSymbol)?;
        Ok(Self(anchor))
    }

    #[must_use]
    pub(crate) const fn anchor(&self) -> &Anchor {
        &self.0
    }

    #[must_use]
    pub(crate) fn file(&self) -> &str {
        &self.0.file
    }

    #[must_use]
    pub(crate) fn symbol(&self) -> &str {
        &self.0.symbol
    }
}

/// How an anchor reaches a path, the nearest first: at a symbol in it, as
/// the path itself, or as a directory above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    Symbol,
    File,
    /// `levels` segments above the path: 1 for the directory that holds it.
    Directory {
        levels: usize,
    },
}

impl fmt::Display for Anchor {
    /// `file` or `file::symbol`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        match self.symbol() {
            Some(symbol) => write!(f, "::{symbol}"),
            None => Ok(()),
        }
    }
}

/// Why an anchor is refused: its `file` out of the path grammar
/// ([`PathFault`]), or its `symbol` empty, too long or holding a hidden
/// character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorFault {
    Path(PathFault),
    EmptySymbol,
    SymbolTooLong,
    /// A character no text may hold (`store::model::text`), at its byte offset.
    SymbolCharacter {
        found: char,
        at: usize,
    },
}

impl fmt::Display for AnchorFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(fault) => write!(f, "an anchor's `file` {fault}"),
            Self::EmptySymbol => f.write_str("an anchor's `symbol` is empty"),
            Self::SymbolTooLong => write!(
                f,
                "an anchor's `symbol` is longer than {MAX_ANCHOR_SYMBOL_BYTES} bytes"
            ),
            Self::SymbolCharacter { found, at } => {
                write!(f, "an anchor's `symbol` {}", Character(*found, *at))
            }
        }
    }
}

fn symbol_fault(symbol: &str) -> Option<AnchorFault> {
    if symbol.trim().is_empty() {
        Some(AnchorFault::EmptySymbol)
    } else if symbol.len() > MAX_ANCHOR_SYMBOL_BYTES {
        Some(AnchorFault::SymbolTooLong)
    } else if let Some((found, at)) = hidden_character(symbol) {
        Some(AnchorFault::SymbolCharacter { found, at })
    } else {
        None
    }
}

// -- Constants ---------------------------------------------------------------

/// The format this binary reads and writes. A change to the on-disk shape
/// raises it and appends the step that reaches it to the migration registry
/// (`store/format/migration/steps.rs`).
pub const FORMAT_VERSION: FormatVersion = FormatVersion::new(0, 6, 0);

/// The component every project has without a file: its decisions are the
/// rules that hold everywhere.
pub(crate) const PROJECT_COMPONENT: &str = "project";

pub(crate) const STORE_DIR: &str = ".trurlic";

pub(crate) const PROJECT_FILE: &str = "project.toml";

pub(crate) const COMPONENTS_DIR: &str = "components";

pub(crate) const DECISIONS_DIR: &str = "decisions";

pub(crate) const STATE_DIR: &str = ".state";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::model::limits::MAX_ANCHOR_PATH_BYTES;
    use crate::store::testing::{rule, sample_decision};

    const DECISION: &str = r#"
component = "auth"
choice = "Sign tokens"
reason = "Verification needs no session store"
status = "accepted"
created = "2025-06-01T10:30:00Z"
"#;

    fn decision(extra: &str) -> Result<Decision, toml::de::Error> {
        toml::from_str(&format!("{DECISION}{extra}"))
    }

    #[test]
    fn a_minimal_decision_reads_with_empty_sets() {
        let read = decision("").unwrap();
        assert_eq!(read.status, Status::Accepted { via: None });
        assert!(read.alternatives.is_empty());
        assert!(read.anchors.is_empty() && read.depends_on.is_empty());
        assert_eq!(read.origin, None);
    }

    #[test]
    fn status_and_its_fields_read_as_one_value() {
        let accepted = decision("accepted_via = \"cli\"\n").unwrap();
        assert_eq!(
            accepted.status,
            Status::Accepted {
                via: Some(AcceptedVia::Cli)
            }
        );
        let revision = toml::from_str::<Decision>(&format!(
            "{}\n[accepted_text]\nchoice = \"Old\"\nreason = \"The text the owner accepted\"\n",
            DECISION.replace("accepted", "proposed")
        ))
        .unwrap();
        let Status::Proposed {
            accepted_text: Some(text),
        } = revision.status
        else {
            panic!("{:?}", revision.status);
        };
        assert_eq!(text.choice, "Old");
        assert_eq!(text.via, None);
        let revision = toml::from_str::<Decision>(&format!(
            "{}\n[accepted_text]\nchoice = \"Old\"\nreason = \"The text the owner accepted\"\n\
             accepted_via = \"elicitation\"\n",
            DECISION.replace("accepted", "proposed")
        ))
        .unwrap();
        let Status::Proposed {
            accepted_text: Some(text),
        } = revision.status
        else {
            panic!("{:?}", revision.status);
        };
        assert_eq!(text.via, Some(AcceptedVia::Elicitation));
    }

    #[test]
    fn a_status_its_fields_contradict_is_refused() {
        let proposed = DECISION.replace("accepted", "proposed");
        let err =
            toml::from_str::<Decision>(&format!("{proposed}accepted_via = \"cli\"\n")).unwrap_err();
        assert!(err.message().contains("`accepted_via` is set"), "{err}");

        let err = decision("\n[accepted_text]\nchoice = \"Old\"\nreason = \"Old reason text\"\n")
            .unwrap_err();
        assert!(err.message().contains("`accepted_text` is set"), "{err}");
    }

    #[test]
    fn an_unknown_key_is_refused_in_every_type() {
        assert!(decision("name = \"sign-tokens\"\n").is_err());
        assert!(decision("anchors = [{ file = \"a.rs\", line = 3 }]\n").is_err());
        assert!(
            decision("\n[accepted_text]\nchoice = \"c\"\nreason = \"r\"\nweight = 1\n").is_err()
        );
        assert!(toml::from_str::<Component>("description = \"\"\nname = \"auth\"\n").is_err());
        let project = "format_version = \"0.6.0\"\nname = \"x\"\nplacement = \"tracked\"\n";
        assert!(toml::from_str::<Project>(project).is_ok());
        assert!(toml::from_str::<Project>(&format!("{project}[budget]\n")).is_err());
        assert!(toml::from_str::<Project>(&format!("{project}[quality]\nlimit = 1\n")).is_err());
        let ownership = format!("{project}[ownership]\nask_later = []\n");
        let err = toml::from_str::<Project>(&ownership).unwrap_err();
        assert!(err.message().contains("unknown field `ask_later`"), "{err}");
    }

    #[test]
    fn an_anchor_path_has_one_spelling_below_the_root() {
        for (file, fault) in [
            ("", PathFault::Empty),
            ("/etc/passwd", PathFault::Absolute),
            ("C:/x.rs", PathFault::Absolute),
            ("D:", PathFault::Absolute),
            ("../x.rs", PathFault::Traversal),
            ("src/../../x.rs", PathFault::Traversal),
            ("src\\x.rs", PathFault::Backslash),
            ("src/\u{0}x.rs", PathFault::Character { found: '\0', at: 4 }),
            ("src/\nx.rs", PathFault::Character { found: '\n', at: 4 }),
            (
                "src/x\u{202E}.rs",
                PathFault::Character {
                    found: '\u{202E}',
                    at: 5,
                },
            ),
            ("./src/x.rs", PathFault::Unnormalized),
            (".", PathFault::Unnormalized),
            ("src//x.rs", PathFault::Unnormalized),
            ("src/", PathFault::Unnormalized),
        ] {
            assert_eq!(
                Anchor::new(file.into(), None),
                Err(AnchorFault::Path(fault)),
                "{file:?}"
            );
        }
        let long = "x".repeat(MAX_ANCHOR_PATH_BYTES + 1);
        assert_eq!(
            Anchor::new(long, None),
            Err(AnchorFault::Path(PathFault::TooLong))
        );
        for file in ["src/store", "src/a..b.rs", "src/a:b.rs", "README.md"] {
            assert!(Anchor::new(file.into(), None).is_ok(), "{file}");
        }
    }

    #[test]
    fn an_anchor_symbol_is_one_non_blank_line() {
        let anchor = |symbol: &str| Anchor::new("src/a.rs".into(), Some(symbol.into()));
        assert_eq!(anchor(" "), Err(AnchorFault::EmptySymbol));
        assert_eq!(
            anchor("a\nb"),
            Err(AnchorFault::SymbolCharacter { found: '\n', at: 1 })
        );
        assert_eq!(
            anchor("a\u{200B}b"),
            Err(AnchorFault::SymbolCharacter {
                found: '\u{200B}',
                at: 1
            })
        );
        assert_eq!(
            anchor(&"s".repeat(MAX_ANCHOR_SYMBOL_BYTES + 1)),
            Err(AnchorFault::SymbolTooLong)
        );
        assert_eq!(
            anchor("Store::load_state").unwrap().to_string(),
            "src/a.rs::Store::load_state"
        );
    }

    #[test]
    fn an_anchor_reaches_its_own_path_and_the_paths_below_by_whole_segments() {
        let anchor = |file: &str, symbol: Option<&str>| {
            Anchor::new(file.into(), symbol.map(str::to_owned)).unwrap()
        };
        let path = "src/store/load.rs";
        let cases = [
            (anchor(path, Some("load")), Some(Reach::Symbol)),
            (anchor(path, None), Some(Reach::File)),
            (
                anchor("src/store", None),
                Some(Reach::Directory { levels: 1 }),
            ),
            (
                anchor("src", Some("x")),
                Some(Reach::Directory { levels: 2 }),
            ),
            (anchor("src/store/load.rs/x", None), None),
            (anchor("src/sto", None), None),
            (anchor("src/store/load", None), None),
            (anchor("lib", None), None),
        ];
        for (anchor, reach) in cases {
            assert_eq!(anchor.reach(path), reach, "{anchor}");
        }
    }

    #[test]
    fn anchors_order_by_file_then_symbol_with_the_bare_file_first() {
        let anchor = |file: &str, symbol: Option<&str>| {
            Anchor::new(file.into(), symbol.map(str::to_owned)).unwrap()
        };
        let set: BTreeSet<Anchor> = [
            anchor("b.rs", None),
            anchor("a.rs", Some("g")),
            anchor("a.rs", None),
            anchor("a.rs", Some("f")),
        ]
        .into();
        let order: Vec<String> = set.iter().map(ToString::to_string).collect();
        assert_eq!(order, ["a.rs", "a.rs::f", "a.rs::g", "b.rs"]);
    }

    /// A revision keeps the accepted proof governing and proposes its own
    /// only where it differs; any other decision governs by its own.
    #[test]
    fn the_accepted_proof_governs_a_revision_and_a_different_own_proof_is_proposed() {
        let own = rule(&["src/a"], &[]);
        let accepted = rule(&["src/b"], &[]);
        let revision = |accepted_proof: Option<&Proof>| {
            let mut decision = sample_decision("store");
            decision.proof = Some(own.clone());
            decision.status = Status::Proposed {
                accepted_text: Some(AcceptedText {
                    choice: decision.choice.clone(),
                    reason: decision.reason.clone(),
                    alternatives: Vec::new(),
                    via: None,
                    proof: accepted_proof.cloned(),
                }),
            };
            decision
        };
        let mut recorded = sample_decision("store");
        recorded.proof = Some(own.clone());

        let differs = revision(Some(&accepted));
        let same = revision(Some(&own));
        let added = revision(None);

        let proofs = |decision: &Decision| {
            let Proofs {
                governing,
                proposed,
            } = decision.proofs();
            (governing.cloned(), proposed.cloned())
        };
        assert_eq!(proofs(&differs), (Some(accepted), Some(own.clone())));
        assert_eq!(proofs(&same), (Some(own.clone()), None));
        assert_eq!(proofs(&added), (None, Some(own.clone())));
        assert_eq!(proofs(&recorded), (Some(own), None));
    }
}
