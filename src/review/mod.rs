//! The review of a change, judged from what a shell hands in: the graph
//! of the side after with the decisions on the changed paths, the paths
//! with how each changed and the lines each put on the side after, the
//! code of both sides, and the decisions of the graph's two sides. It
//! gives the decisions the change touched by their code and those near it
//! (`touched.rs`), those that depend on the touched (`dependents.rs`),
//! what the change did to the decisions themselves (`interdiff.rs`), what
//! of the accepted decisions waits for the owner (`accepted.rs`), and
//! the changed definitions no decision covers, with each file's hunks for
//! a gutter (`coverage.rs`). Pure: it reads no file, runs no git and reads
//! no clock, so one change judged twice is judged alike, whichever tree or
//! revision its sides came from.

mod accepted;
mod coverage;
mod dependents;
mod interdiff;
mod touched;

pub(crate) use accepted::{AcceptedChange, AcceptedKind, accepted_changes};
pub(crate) use coverage::{
    Blank, Coverage, Hunks, LeftOut, NewLines, Run, Unindexed, coverage, hunks,
};
pub(crate) use dependents::dependents;
pub(crate) use interdiff::{Fields, Gone, GraphSides, Revision, RevisionKind, interdiff, recorded};
pub(crate) use touched::{
    Change, CodeEdit, Edit, How, Touch, Touched, Touches, Unjudged, Unread, candidates, code_paths,
    submodules, touched,
};

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use crate::purity::{AllowList, Crate};

    /// What `review` may name: the code index's facts, and the graph's
    /// value types it judges, compares and orders. None of them holds a
    /// path or reads a file.
    const REVIEW: AllowList = AllowList {
        modules: &["review", "code"],
        store_items: &[
            "AcceptedText",
            "Anchor",
            "ByHand",
            "Decision",
            "ProjectState",
            "Proof",
            "Reach",
            "Reached",
            "RemovalKind",
            "Status",
            "StatusName",
            "Text",
            "Waits",
        ],
        std_items: &[],
        crates: &[],
        crate_items: &[],
    };

    /// `crate::purity` states what the check cannot see.
    #[test]
    pub(crate) fn the_review_module_names_nothing_but_what_its_allow_list_holds() {
        let source = Crate::read(Path::new(env!("CARGO_MANIFEST_DIR")));

        assert_eq!(source.faults("review", &REVIEW), Vec::<String>::new());
    }
}
