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

use super::anchor::Anchor;
use super::hooks::Hooks;
use super::ownership::Ownership;
use super::proof::{Proof, Proofs};
use super::quality::Quality;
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
    /// What the commit gate does; absent means it reports.
    #[serde(default)]
    pub(crate) hooks: Hooks,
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

    /// The placement the bytes of a `project.toml` of any format state,
    /// read past every other key; `None` where they state none, or are no
    /// TOML, or the key holds no placement.
    #[must_use]
    pub(crate) fn stated_in(project: &[u8]) -> Option<Self> {
        /// `project.toml` with every key but `placement` passed over.
        #[derive(Deserialize)]
        struct Stated {
            placement: Option<Placement>,
        }
        toml::from_slice::<Stated>(project).ok()?.placement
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
    /// A removal or merge of the decision that waits for the owner; only a
    /// decision the owner accepted once carries one.
    pub(crate) removal: Option<Removal>,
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

    /// The status of a proposed revision whose text, its proof included,
    /// is back at the accepted text it keeps: accepted again, as the owner
    /// accepted it. `None` for any other decision.
    #[must_use]
    pub(crate) fn accepted_again(&self) -> Option<Status> {
        match &self.status {
            Status::Proposed {
                accepted_text: Some(accepted),
            } if Text::kept(accepted) == Text::of(self) => {
                Some(Status::Accepted { via: accepted.via })
            }
            Status::Proposed { .. } | Status::Accepted { .. } => None,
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
    /// The owner answered on the page `trurlic ui` serves.
    Ui,
}

impl AcceptedVia {
    #[must_use]
    pub(in crate::store) const fn as_str(self) -> &'static str {
        match self {
            Self::Elicitation => "elicitation",
            Self::Cli => "cli",
            Self::Ui => "ui",
        }
    }
}

/// A removal or merge of an accepted decision that waits for the owner,
/// as `[removal]` states it: the owner confirms it, which deletes the
/// file, or keeps the decision, which drops the table.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RemovalFields")]
pub(crate) struct Removal {
    /// The `origin` of the batch that removed it; `None` for a batch with
    /// none.
    pub(crate) origin: Option<String>,
    /// Whether the removal stopped the decision governing when it was made
    /// and ran its effects then, as it does for one that asked no one
    /// first; else the decision governs until the owner answers and the
    /// confirmation runs them. Written once, by the op that removed it: an
    /// edit of `[ownership] ask_first` afterwards moves nothing. Absent,
    /// `false`: a `[removal]` written by hand governs and runs nothing
    /// before the owner confirms it.
    pub(crate) stopped: bool,
    pub(crate) kind: RemovalKind,
}

/// What a [`Removal`] does once the owner confirms it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemovalKind {
    /// Removed; each edge that pointed at it points at `repoint_to`
    /// instead, or is dropped for `None`.
    Remove { repoint_to: Option<String> },
    /// Folded into the decision `into`, which keeps its own text.
    Merge { into: String },
}

impl RemovalKind {
    /// The decision it names: a merge's survivor, a remove's heir.
    #[must_use]
    pub(crate) fn target(&self) -> Option<&str> {
        match self {
            Self::Remove { repoint_to } => repoint_to.as_deref(),
            Self::Merge { into } => Some(into),
        }
    }
}

/// `[removal]` as TOML states it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovalFields {
    origin: Option<String>,
    #[serde(default)]
    stopped: bool,
    merge_into: Option<String>,
    repoint_to: Option<String>,
}

/// `[removal]` that names both a survivor and an heir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BothTargets;

impl fmt::Display for BothTargets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "`[removal]` sets both `merge_into` and `repoint_to`: a merge points the edges at \
             the decision it merges into",
        )
    }
}

impl TryFrom<RemovalFields> for Removal {
    type Error = BothTargets;

    fn try_from(fields: RemovalFields) -> Result<Self, BothTargets> {
        let kind = match (fields.merge_into, fields.repoint_to) {
            (Some(_), Some(_)) => return Err(BothTargets),
            (Some(into), None) => RemovalKind::Merge { into },
            (None, repoint_to) => RemovalKind::Remove { repoint_to },
        };
        Ok(Self {
            origin: fields.origin,
            stopped: fields.stopped,
            kind,
        })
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

/// The text of a decision the owner accepts: what an `accept` takes of a
/// proposal and a revision keeps of the accepted decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Text<'s> {
    pub(crate) choice: &'s str,
    pub(crate) reason: &'s str,
    pub(crate) alternatives: &'s [String],
    pub(crate) proof: Option<&'s Proof>,
}

impl<'s> Text<'s> {
    /// The text `decision` holds.
    #[must_use]
    pub(crate) fn of(decision: &'s Decision) -> Self {
        Self {
            choice: &decision.choice,
            reason: &decision.reason,
            alternatives: &decision.alternatives,
            proof: decision.proof.as_ref(),
        }
    }

    /// The text `accepted`, kept by a revision, holds.
    #[must_use]
    pub(crate) fn kept(accepted: &'s AcceptedText) -> Self {
        Self {
            choice: &accepted.choice,
            reason: &accepted.reason,
            alternatives: &accepted.alternatives,
            proof: accepted.proof.as_ref(),
        }
    }

    /// The text `decision` holds as accepted: its own where it is
    /// accepted, the one a revision keeps; `None` for a proposal never
    /// accepted.
    #[must_use]
    pub(crate) fn accepted(decision: &'s Decision) -> Option<Self> {
        match &decision.status {
            Status::Accepted { .. } => Some(Self::of(decision)),
            Status::Proposed {
                accepted_text: Some(text),
            } => Some(Self::kept(text)),
            Status::Proposed {
                accepted_text: None,
            } => None,
        }
    }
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
    removal: Option<Removal>,
}

/// A status its fields contradict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFault {
    /// `accepted_via` on a proposed decision.
    ProposedWithVia,
    /// `accepted_text` on an accepted decision.
    AcceptedWithText,
    /// `[removal]` on a decision the owner never accepted, which a remove
    /// deletes at once.
    RemovalOfProposal,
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
            Self::RemovalOfProposal => {
                "`[removal]` is set on a decision the owner never accepted: only the removal \
                 of an accepted decision waits for the owner"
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
        if fields.removal.is_some() && !status.ever_accepted() {
            return Err(StatusFault::RemovalOfProposal);
        }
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
            removal: fields.removal,
        })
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

    /// `[removal]` reads as a remove, with or without an heir, or as a
    /// merge; one naming both targets, one on a decision never accepted and
    /// one with a key of its own are refused at the read.
    #[test]
    fn a_removal_reads_as_one_kind_and_only_on_a_decision_once_accepted() {
        let merge = "\n[removal]\norigin = \"one\"\nstopped = true\nmerge_into = \"b\"\n";
        assert_eq!(
            decision(merge).unwrap().removal,
            Some(Removal {
                origin: Some("one".into()),
                stopped: true,
                kind: RemovalKind::Merge { into: "b".into() }
            })
        );
        let remove = decision("\n[removal]\n").unwrap();
        let kind = RemovalKind::Remove { repoint_to: None };
        assert_eq!(remove.removal.map(|removal| removal.kind), Some(kind));

        let both = decision("\n[removal]\nmerge_into = \"b\"\nrepoint_to = \"c\"\n");
        let err = both.unwrap_err();
        assert!(err.message().contains("sets both"), "{err}");
        let proposed = DECISION.replace("accepted", "proposed");
        let err = toml::from_str::<Decision>(&format!("{proposed}\n[removal]\n")).unwrap_err();
        assert!(err.message().contains("never accepted"), "{err}");
        assert!(decision("\n[removal]\nweight = 1\n").is_err());
        let revision = "\n[accepted_text]\nchoice = \"Old\"\nreason = \"Old reason text\"\n";
        let revised = format!("{proposed}{revision}\n[removal]\n");
        assert!(toml::from_str::<Decision>(&revised).is_ok());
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
