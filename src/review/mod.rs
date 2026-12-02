//! The review of a change: which decisions it touched and how, judged
//! from what a shell hands in, the decisions on its changed paths, the
//! paths with how each changed, and the code of both sides. Pure: it reads
//! no file, runs no git and reads no clock, so one change judged twice is
//! judged alike, whichever tree or revision its sides came from.

mod touched;

pub(crate) use touched::{Change, CodeEdit, Edit, How, Touched, Unjudged, Unread, touched};

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use crate::purity::{AllowList, Crate};

    /// What `review` may name: the code index's facts, and the graph's
    /// value types it judges and orders. None of them holds a path.
    const REVIEW: AllowList = AllowList {
        modules: &["review", "code"],
        store_items: &["Anchor", "Reach", "Reached"],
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
