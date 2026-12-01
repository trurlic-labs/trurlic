//! The step from format 0.5 to 0.6: the keys no rule reads leave the graph,
//! each counted in the report.
//!
//! A component's `connects_to`, a decision's `tags` and the project's
//! `description` are dropped. `tags` leaves the `fields` of every
//! `[quality]` pattern, and a pattern left with no field reads nothing, so
//! it is dropped too. The backup `migrate` keeps holds the values.

use toml::{Table, Value};

use crate::Result;

use super::report::Fact;
use super::tree::{File, Tree};

/// The `fields` name a 0.5 pattern gave a decision's tags.
const TAGS: &str = "tags";

pub(super) fn cut(tree: &mut Tree) -> Result<()> {
    let mut edges = Dropped::default();
    let mut tags = Dropped::default();
    for (file, table) in &mut tree.files {
        match file {
            File::Component(_) => edges.count(table.remove("connects_to")),
            File::Decision(_) => tags.count(table.remove(TAGS)),
            // The project's keys are cut below; no tree in format 0.5 holds
            // an index or a pattern (`Store::read_tree`).
            File::Project | File::Index | File::Pattern(_) => {}
        }
    }
    let description = tree.project().remove("description");
    let described = description.is_some_and(|value| value.as_str() != Some(""));
    let patterns = cut_pattern_fields(tree.project());
    let facts = &mut tree.facts;
    if edges.files > 0 {
        facts.push(Fact::ComponentEdges {
            edges: edges.values,
            components: edges.files,
        });
    }
    if tags.files > 0 {
        facts.push(Fact::DecisionTags {
            tags: tags.values,
            decisions: tags.files,
        });
    }
    if described {
        facts.push(Fact::ProjectDescription);
    }
    if let Some(fact) = patterns {
        facts.push(fact);
    }
    Ok(())
}

/// What one key held across the files the step took it out of: the files
/// whose key held a value, and the values. An empty list, which a step
/// before this one may leave, holds none.
#[derive(Default)]
struct Dropped {
    files: usize,
    values: usize,
}

impl Dropped {
    /// `removed`, the key's value in one file: each element of a list, or
    /// the value itself.
    fn count(&mut self, removed: Option<Value>) {
        let values = removed.map_or(0, |value| value.as_array().map_or(1, Vec::len));
        if values > 0 {
            self.files += 1;
            self.values += values;
        }
    }
}

/// Take `tags` out of the `fields` of each pattern of `project`'s
/// `[quality]`, dropping a pattern it leaves with no field; the fact that
/// counts both, or `None` when no pattern listed it.
fn cut_pattern_fields(project: &mut Table) -> Option<Fact> {
    let patterns = project
        .get_mut("quality")
        .and_then(Value::as_table_mut)
        .and_then(|quality| quality.get_mut("patterns"))
        .and_then(Value::as_array_mut)?;
    let (mut read_tags, mut dropped) = (0, 0);
    patterns.retain_mut(|pattern| {
        let fields = pattern.get_mut("fields").and_then(Value::as_array_mut);
        let Some(fields) = fields else {
            return true;
        };
        let before = fields.len();
        fields.retain(|field| field.as_str() != Some(TAGS));
        if fields.len() == before {
            return true;
        }
        read_tags += 1;
        let empty = fields.is_empty();
        dropped += usize::from(empty);
        !empty
    });
    (read_tags > 0).then_some(Fact::PatternTags {
        patterns: read_tags,
        dropped,
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing::fixture_tree;
    use super::*;

    fn strings(value: &Value) -> Vec<&str> {
        let list = value.as_array().unwrap().iter();
        list.map(|item| item.as_str().unwrap()).collect()
    }

    /// The 0.5.0 fixture holds each key the step drops: three edges of two
    /// components, three tags of two decisions, a description, and two
    /// patterns that read `tags`, one of them nothing else.
    #[test]
    fn the_dropped_keys_leave_every_file_and_each_is_counted() {
        let (_tmp, mut tree) = fixture_tree("0.5.0");

        cut(&mut tree).unwrap();

        for (file, table) in &tree.files {
            for key in ["connects_to", TAGS, "description"] {
                let kept = matches!(file, File::Component(_)) && key == "description";
                assert_eq!(table.contains_key(key), kept, "{file}: {key}");
            }
        }
        assert_eq!(
            tree.facts,
            [
                Fact::ComponentEdges {
                    edges: 3,
                    components: 2
                },
                Fact::DecisionTags {
                    tags: 3,
                    decisions: 2
                },
                Fact::ProjectDescription,
                Fact::PatternTags {
                    patterns: 2,
                    dropped: 1
                },
            ]
        );
        assert!(tree.losses.is_empty(), "{:?}", tree.losses);
    }

    #[test]
    fn a_pattern_keeps_its_other_fields_and_one_with_none_left_is_dropped() {
        let (_tmp, mut tree) = fixture_tree("0.5.0");

        cut(&mut tree).unwrap();

        let patterns = tree.project()["quality"]["patterns"].as_array().unwrap();
        let fields: Vec<Vec<&str>> = patterns.iter().map(|p| strings(&p["fields"])).collect();
        assert_eq!(fields, [vec!["choice", "reason"], vec!["alternatives"]]);
    }

    #[test]
    fn a_graph_that_holds_none_of_the_keys_reports_nothing() {
        let (_tmp, mut tree) = fixture_tree("0.5.0");
        cut(&mut tree).unwrap();
        tree.facts.clear();

        cut(&mut tree).unwrap();

        assert_eq!(tree.facts, []);
    }
}
