//! A module file a module in a function declares: the function adds no
//! directory. Its function reads each path by what binds the path's first
//! name where it stands: a block's `use`, the innermost winning, a glob of
//! a block, a generic parameter, or nothing, which leads out of the crate.

pub fn reached_by_test<tally: Default>() {
    use crate::books as shelf;
    shelf::open();
    {
        use crate::rules as shelf;
        shelf::sign(1);
    }
    {
        use crate::books::*;
        Catalog::new();
    }
    tally::default();
    serde_json::json!({});
}
