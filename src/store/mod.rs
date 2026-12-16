//! The decision graph on disk: `.trurlic/` read into a [`ProjectState`],
//! validated, and written through a journaled commit, a [`Writer`]'s for
//! every write but `init` and `migrate`, which under `shared` placement
//! ends with a commit to the graph's own git repository.
//!
//! Its parts depend one way, each naming only those before it: `model`
//! holds the files' values; `graph` the loaded state and its judgements;
//! `format` reads and writes the files and holds the steps from older
//! formats; `quality` compiles the bar a write holds a decision to;
//! `write` opens the graph under its lock and commits to it; `apply`,
//! `cache` and `corpus` build on those. Code outside the store names its
//! items through the re-exports here.

mod apply;
mod cache;
#[cfg(any(test, feature = "bench"))]
pub(crate) mod corpus;
mod format;
mod graph;
mod model;
mod quality;
#[cfg(test)]
pub(crate) mod testing;
mod write;

pub(crate) use apply::Effect;
pub(crate) use apply::{
    AddComponent, AnchorInput, Answer, Answered, Applied, Batch, Done, Field, GivenAnchors,
    LeftRepair, ListEdit, Merge, MergeExpects, Op, OpKind, PatternNote, Pending, Record, Refusal,
    Remove, RemoveComponent, RemoveProof, Rename, Repair, RepairAnchors, Repaired, Revise,
    ReviseComponent, Unanswered, Verdict, Warning, WarningName,
};
#[cfg(test)]
pub(crate) use apply::{WarnMatch, WarningKind};
pub(crate) use cache::SymbolsKey;
#[cfg(test)]
pub(crate) use corpus::seeded;
pub use format::Store;
pub(crate) use format::TextKey;
pub(crate) use format::{
    Fact, Loss, MigrationReport, PatternRecord, PlacementBasis, PlacementSource,
};
pub(crate) use format::{Overlay, parse_decision};
pub(crate) use format::{PlacementDoubt, StorePathFault};
pub(crate) use format::{ReadFailure, read_regular, read_regular_nofollow};
pub(crate) use format::{is_dir_at, make_dir};
pub use graph::ProjectState;
pub(crate) use graph::{
    ASKS_FIRST, HELD_BY, Issue, IssueKind, Label, LinkedGraph, MainWorktree, PlacementFacts,
    Reached, Strictness, Waiting, Waits, WorkTreeFacts, text_faulty,
};
pub(crate) use model::limits;
pub(crate) use model::{
    AcceptedText, AcceptedVia, Anchor, CODE_ROOT, CommitGate, DECISIONS_DIR, Decision, EdgeRule,
    FormatVersion, Level, PROJECT_COMPONENT, PROJECT_FILE, PathFault, Proof, ProofInput, ProofKind,
    Quality, Reach, Removal, RemovalKind, RuleInput, STORE_DIR, Status, StatusName, TestInput,
    Text, Timestamp, TimestampError, path_fault, visible, visible_lines,
};
pub use model::{FORMAT_VERSION, Placement};
pub(crate) use quality::Bar;
pub(crate) use quality::{PreparedBar, QualityFault, Shortfall};
pub(crate) use write::{BACKUP_REPORT_FILE, ByHand, GITIGNORE, GraphRange, HistoryFinding, Writer};
pub(crate) use write::{replace_file, replace_program, stage_init};

#[cfg(test)]
pub(crate) use apply::{NodeKind, OpAt, Rule};
#[cfg(test)]
pub(crate) use graph::NodeFile;
#[cfg(test)]
pub(crate) use model::{
    AnchorFault, DecisionField, NameFault, Pattern, STATE_DIR, TextFault, TextField, WordRange,
};
#[cfg(test)]
pub(crate) use quality::PatternMatch;

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use crate::purity::Crate;

    /// The parts of the store, each after every part its code may name.
    pub(crate) const PARTS: [&str; 8] = [
        "model", "graph", "format", "quality", "write", "apply", "cache", "corpus",
    ];

    /// What every part may name outside the store: the error, the console,
    /// git and the failpoints.
    pub(crate) const OUTSIDE: [&str; 5] = ["Error", "Result", "console", "git", "failpoint"];

    /// A part names the store's items through the parts it may name, never
    /// through the re-exports of the store's root, which hide the part an
    /// item belongs to; the store as a whole names nothing outside it but
    /// [`OUTSIDE`], its arrow of the module map. `crate::purity` states
    /// what the check cannot see.
    #[test]
    pub(crate) fn each_part_of_the_store_names_only_the_parts_before_it() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));
        let parts: Vec<String> = PARTS.iter().map(|part| format!("store::{part}")).collect();
        for (index, part) in parts.iter().enumerate() {
            let within: Vec<&str> = parts[..=index]
                .iter()
                .map(String::as_str)
                .chain(OUTSIDE)
                .collect();

            let found = source.places_beyond(part, &within);

            assert_eq!(found, Vec::<String>::new(), "{part}");
        }
        let within: Vec<&str> = parts.iter().map(String::as_str).chain(OUTSIDE).collect();
        assert_eq!(source.places_beyond("store", &within), Vec::<String>::new());
    }
}
