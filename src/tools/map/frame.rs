//! A file's frame: its spec, its arguments, what it shows, and how its
//! items are cut into pages.
//!
//! A frame's items are one order: each decision the frame names with its
//! choice, the decisions on the file whole, the symbol anchors on it that
//! cover no line, the line ranges, the definitions, then the imports that
//! resolve to no file. A page lists them
//! from a position while they fit beside what it leaves out, and `next`
//! names the position of the first item
//! after it, so a walk from `next` to `next` lists each item once. A type
//! whose impls in other files pass a page alone is listed with them left
//! out and counted; an item that passes a page even so is listed by no
//! page and counted in `too_large`.

use crate::budget::MAX_TOOL_RESULT_BYTES;
use crate::lint::anchors::{AnchorFinding, Unasked};
use crate::sources::{
    self, AnchoredDecision, DEFINITION_KINDS, Doc, FileDefinition, Frame, ImplBlock, Impls,
    IndexState, LineRange, ListedDecision, UnresolvedImport, UnspannedAnchor, VISIBILITIES,
};
use crate::store::{ProjectState, StatusName, Store};
use crate::tools::paging::{cut, fill, position};
use crate::tools::result::ToolError;
use crate::tools::spec::kinds::{Address, Position};
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::tool::{Access, Destructive, Outcome, ToolSpec};
use crate::tools::spec::{Args, Fields, Output, Shown, to_value};
use crate::tools::truncate::json_len;

use super::child::declare_roles;
use super::tool::MAX_ADDRESS_BYTES;

pub(crate) static FRAME: ToolSpec<FrameArgs, FramePage> = ToolSpec {
    name: "map_frame",
    title: "Map: a file's frame",
    description: DESCRIPTION,
    destructive: Destructive::No,
    access: Access::Read(frame),
};

const DESCRIPTION: &str = "One file of the code tree: its lines, whether the index read it, the \
decisions on it, each with its choice, and on its line ranges, its definitions, and its imports \
that resolve to no file, paged from `from_position`.";

/// The arguments of `map_frame`, and of `trurlic map --frame`.
#[derive(Debug)]
pub(crate) struct FrameArgs {
    file: String,
    from_position: Option<usize>,
}

impl Args for FrameArgs {
    fn declare(fields: &mut Fields<'_, '_>) -> Self {
        let address = Address {
            max_bytes: MAX_ADDRESS_BYTES,
            code_root: fields.code_root(),
        };
        Self {
            file: fields.required(
                "file",
                "The address of a file node, its path from the code root, as a level gives \
                 it, or the absolute path under it.",
                &address,
            ),
            from_position: fields.optional(
                "from_position",
                "The position of the first item to list: a previous page's `next`.",
                &Position,
            ),
        }
    }
}

/// What `map_frame` answers: a page of one file's frame.
pub(crate) struct FramePage {
    /// The frame, its lists holding the page's items.
    frame: Frame,
    /// The items of the frame, on every page.
    total: usize,
    /// The items after the page.
    omitted: usize,
    /// The items before `next` that no page lists.
    too_large: usize,
    /// The position of the first item after the page.
    next: Option<usize>,
}

/// An item of a frame, in the frame's order of kinds.
enum Item {
    Decision(ListedDecision),
    OnFile(AnchoredDecision),
    Unspanned(UnspannedAnchor),
    Range(LineRange),
    Definition(FileDefinition),
    Unresolved(UnresolvedImport),
}

/// The page of the frame of the file at `arguments.file` that starts at
/// `arguments.from_position`.
fn frame(store: &Store, state: &ProjectState, arguments: FrameArgs) -> Outcome<FramePage> {
    let FrameArgs {
        file,
        from_position,
    } = arguments;
    let frame = sources::frame(store, state, &file).ok_or_else(|| no_file(&file))?;
    page(frame, from_position)
}

/// The refusal of `file`, which names no file node of the code tree.
fn no_file(file: &str) -> ToolError {
    let message = format!(
        "`{file}` is no file node of the code tree: a frame takes a file node's address, its \
         path from the code root, as a level gives it"
    );
    ToolError::invalid("file", message)
}

/// The page of `frame` from the position `from`, the argument
/// `from_position`.
fn page(mut frame: Frame, from: Option<usize>) -> Outcome<FramePage> {
    let items = items(&mut frame);
    let total = items.len();
    let start = position(from, total)?;
    let mut page = FramePage {
        frame,
        total,
        omitted: usize::MAX,
        too_large: usize::MAX,
        next: Some(usize::MAX),
    };
    let room = MAX_TOOL_RESULT_BYTES.saturating_sub(json_len(&to_value(&page)));
    let pending = items.into_iter().skip(start).map(|item| (item, room));
    let filled = fill(pending, fitted, |item, previous| {
        let after = previous.is_some_and(|previous| same_list(previous, item));
        bytes(item) + usize::from(after)
    });
    page.too_large = filled.too_large;
    let after = start + filled.listed.len() + filled.too_large;
    page.omitted = total - after;
    page.next = (page.omitted > 0).then_some(after);
    filled.listed.into_iter().for_each(|item| page.list(item));
    Ok(page)
}

/// The items of `frame`, taken out of its lists, in the frame's order.
fn items(frame: &mut Frame) -> Vec<Item> {
    let decisions = std::mem::take(&mut frame.decisions);
    let on_file = std::mem::take(&mut frame.on_file);
    let unspanned = std::mem::take(&mut frame.unspanned_anchors);
    let ranges = std::mem::take(&mut frame.ranges);
    let definitions = std::mem::take(&mut frame.definitions);
    let unresolved = frame.unresolved_imports.as_mut().map(std::mem::take);
    let items = decisions.into_iter().map(Item::Decision);
    items
        .chain(on_file.into_iter().map(Item::OnFile))
        .chain(unspanned.into_iter().map(Item::Unspanned))
        .chain(ranges.into_iter().map(Item::Range))
        .chain(definitions.into_iter().map(Item::Definition))
        .chain(unresolved.into_iter().flatten().map(Item::Unresolved))
        .collect()
}

impl FramePage {
    /// Add `item` to the list of its kind.
    fn list(&mut self, item: Item) {
        let frame = &mut self.frame;
        match item {
            Item::Decision(decision) => frame.decisions.push(decision),
            Item::OnFile(decision) => frame.on_file.push(decision),
            Item::Unspanned(anchor) => frame.unspanned_anchors.push(anchor),
            Item::Range(range) => frame.ranges.push(range),
            Item::Definition(definition) => frame.definitions.push(definition),
            Item::Unresolved(import) => frame
                .unresolved_imports
                .get_or_insert_default()
                .push(import),
        }
    }
}

/// Whether `a` and `b` are items of one list of a page, which a comma
/// parts.
fn same_list(a: &Item, b: &Item) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// The bytes `item` takes as JSON.
fn bytes(item: &Item) -> usize {
    let value = match item {
        Item::Decision(decision) => to_value(decision),
        Item::OnFile(decision) => to_value(decision),
        Item::Unspanned(anchor) => to_value(anchor),
        Item::Range(range) => to_value(range),
        Item::Definition(definition) => to_value(definition),
        Item::Unresolved(import) => to_value(import),
    };
    json_len(&value)
}

/// `item` as a page lists it within `room` bytes: whole, a decision with its
/// choice cut, or a type with its impls in other files left out and
/// counted. `None` when it passes `room` even so.
fn fitted(mut item: Item, room: usize) -> Option<Item> {
    if bytes(&item) <= room {
        return Some(item);
    }
    let over = bytes(&item) - room;
    if let Item::Decision(decision) = &mut item {
        cut(&mut decision.choice, over);
    }
    if let Item::Definition(FileDefinition {
        impls: Some(impls), ..
    }) = &mut item
        && let Some(elsewhere) = &mut impls.elsewhere
    {
        impls.omitted = std::mem::take(elsewhere).len();
    }
    (bytes(&item) <= room).then_some(item)
}

impl Output for FramePage {
    fn declare(fields: &mut Shown<'_, Self>) {
        let address = "Its address, its path from the code root, as a level gives it.";
        fields.required("address", address, &Str, |page| &page.frame.address);
        declare_roles(fields, |page| &page.frame.roles);
        let text = "Whether `/api/text` gives its text: a file in a place the walk reaches, of \
                    a kind it reads or named by an anchor, regular and within its kind's bytes.";
        fields.required("text_given", text, &Bool, |page| &page.frame.text_given);
        let lines = "Its line count; absent when its bytes were not read, which \
                     `index_state` says why.";
        fields.optional("line_count", lines, &Count, |page| {
            page.frame.line_count.as_ref()
        });
        declare_index(fields);
        let total = "The items of the frame, on every page: the six lists below, over all \
                     pages.";
        fields.required("total", total, &Count, |page| &page.total);
        declare_lists(fields);
        declare_code(fields);
        let omitted = "The items after the page, when it leaves any out.";
        fields.optional("omitted", omitted, &Count, |page| {
            (page.omitted > 0).then_some(&page.omitted)
        });
        let too_large = "The items between the page's first and `next` that no page lists, as \
                         one passes a page alone even with its impls left out.";
        fields.optional("too_large", too_large, &Count, |page| {
            (page.too_large > 0).then_some(&page.too_large)
        });
        let next = "The position of the first item after the page: `from_position` lists from \
                    it.";
        fields.optional("next", next, &Count, |page| page.next.as_ref());
    }
}

/// The fields of a [`FramePage`] that say whether the index read its file.
fn declare_index(fields: &mut Shown<'_, FramePage>) {
    let index = Tag {
        all: &IndexState::ALL,
        name: IndexState::as_str,
    };
    let about = "`indexed`, or why the index holds none of it, so it lists no definition: \
                 `not_read` (a file nothing reads, of a kind no resolver reads or data or \
                 prose no anchor names, its lines not read either), `too_large` (past the size a source file may have, or its \
                 kind is indexed within), `not_a_file`, `unreadable`, `no_thread` (no thread \
                 to index it on started), `not_utf8`, `syntax` (TOML or JSON that does not parse), \
                 `too_complex` (past its budget of work or size), `too_deep` (a path past the \
                 nesting bound), `grammar` (a grammar the parser does not load), \
                 `too_many_indentations` (a Python file).";
    fields.required("index_state", about, &index, |page| &page.frame.index_state);
    let cause = "Present when it is not `indexed`: why, as a sentence.";
    fields.optional("cause", cause, &Str, |page| page.frame.cause.as_deref());
}

/// The lists of a [`FramePage`] that the decisions give, each holding
/// the page's items.
fn declare_lists(fields: &mut Shown<'_, FramePage>) {
    let decisions = "Each decision with an anchor on the file, below it or on a directory above \
                     it, once, with its choice and what the page marks it by: those `on_file`, \
                     `unspanned_anchors` and the ranges name, and on a file with no lines one \
                     whose symbol resolves. By name.";
    let kind = Items {
        item: Nested::<ListedDecision>::new(),
    };
    fields.required("decisions", decisions, &kind, |page| &page.frame.decisions);
    let on_file = "The decisions with an anchor on the file whole, or on a directory above it, \
                   with no symbol: they cover every line, and no range lists them, whatever \
                   their symbol anchors cover. By name.";
    let kind = Items {
        item: Nested::<AnchoredDecision>::new(),
    };
    fields.required("on_file", on_file, &kind, |page| &page.frame.on_file);
    let unspanned = "The anchors that cover no line, with their finding: a symbol on the file \
                     that resolves to no definition in this tree, and an anchor on a path below \
                     the file, where nothing can be. By decision.";
    let kind = Items {
        item: Nested::<UnspannedAnchor>::new(),
    };
    fields.required("unspanned_anchors", unspanned, &kind, |page| {
        &page.frame.unspanned_anchors
    });
    let ranges = "Its lines cut into ranges, from line 1 to its line count with no gap or \
                  overlap, each covered by one set of the decisions not in `on_file`, through \
                  the spans their symbol anchors resolve to; a range ends where that set \
                  changes. None when its bytes were not read or it has no line.";
    let kind = Items {
        item: Nested::<LineRange>::new(),
    };
    fields.required("ranges", ranges, &kind, |page| &page.frame.ranges);
}

/// The lists of a [`FramePage`] that its file's code gives, each holding
/// the page's items.
fn declare_code(fields: &mut Shown<'_, FramePage>) {
    let definitions = "Its definitions, in the order of their spans in the file.";
    let kind = Items {
        item: Nested::<FileDefinition>::new(),
    };
    fields.required("definitions", definitions, &kind, |page| {
        &page.frame.definitions
    });
    let unresolved = "Its Rust imports that resolve to no file, those its level counts in \
                      `imports`, re-exports included. By line, then path. Absent where the \
                      index does not read the imports of its code: a file of a language whose \
                      imports it does not read, or with no index. Empty for a file of data, \
                      of prose or of a kind no resolver reads, of which the index counts no \
                      import.";
    let kind = Items {
        item: Nested::<UnresolvedImport>::new(),
    };
    fields.optional("unresolved_imports", unresolved, &kind, |page| {
        page.frame.unresolved_imports.as_ref()
    });
}

impl Output for UnresolvedImport {
    fn declare(fields: &mut Shown<'_, Self>) {
        let line = "The line of its path's last segment.";
        fields.required("line", line, &Count, |import| &import.line);
        let path = "Its path as spelled, a glob's ending `::*` and a macro invoked by name alone \
                    ending `!`.";
        fields.required("path", path, &Str, |import| &import.path);
    }
}

impl Output for AnchoredDecision {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("decision", "The decision's name.", &Str, |decision| {
            &decision.decision
        });
        let status = Tag {
            all: &StatusName::ALL,
            name: StatusName::as_str,
        };
        fields.required("status", "Its status.", &status, |decision| {
            &decision.status
        });
    }
}

impl Output for UnspannedAnchor {
    fn declare(fields: &mut Shown<'_, Self>) {
        let decision = "The decision's name.";
        fields.required("decision", decision, &Str, |anchor| {
            &anchor.decision.decision
        });
        let status = Tag {
            all: &StatusName::ALL,
            name: StatusName::as_str,
        };
        fields.required("status", "Its status.", &status, |anchor| {
            &anchor.decision.status
        });
        let spelled = "The anchor, `file::symbol`.";
        fields.required("anchor", spelled, &Str, |anchor| &anchor.anchor);
        let finding = "Why it resolves to no definition here.";
        let kind = Nested::<AnchorFinding<Unasked>>::new();
        fields.required("finding", finding, &kind, |anchor| &anchor.finding);
    }
}

impl Output for LineRange {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("first_line", "Its first line, from 1.", &Count, |range| {
            &range.first_line
        });
        fields.required("last_line", "Its last line.", &Count, |range| {
            &range.last_line
        });
        let decisions = "The decisions one of whose symbol anchors resolves to a span covering \
                         each of its lines, by name; empty where none does.";
        let kind = Items {
            item: Nested::<AnchoredDecision>::new(),
        };
        fields.required("decisions", decisions, &kind, |range| &range.decisions);
    }
}

impl Output for FileDefinition {
    fn declare(fields: &mut Shown<'_, Self>) {
        let path = "Its path's segments as the index spells them, outermost first, as an \
                    anchor's symbol joins them with `::`: a definition is nested in the one \
                    whose path its own extends.";
        let segments = Texts;
        fields.required("path", path, &segments, |definition| &definition.path);
        let kind = Tag {
            all: DEFINITION_KINDS.as_slice(),
            name: std::convert::identity,
        };
        fields.required("kind", "What it is.", &kind, |definition| &definition.kind);
        let visibility = Tag {
            all: VISIBILITIES.as_slice(),
            name: std::convert::identity,
        };
        let about = "Who may name it, where its source states it.";
        fields.optional("visibility", about, &visibility, |definition| {
            definition.visibility.as_ref()
        });
        let test = "Whether it is test code, by its own mark or its file's.";
        fields.required("test", test, &Bool, |definition| &definition.test);
        let first = "The first line of its span, its attributes and doc comments included.";
        fields.required("first_line", first, &Count, |definition| {
            &definition.first_line
        });
        let last = "The last line of its span.";
        fields.required("last_line", last, &Count, |definition| {
            &definition.last_line
        });
        let doc = "The first paragraph of its doc the index holds: a Rust definition's.";
        let kind = Nested::<Doc>::new();
        fields.optional("doc", doc, &kind, |definition| definition.doc.as_ref());
        let impls = "Present on a struct, an enum or a union of a Rust file alone.";
        let kind = Nested::<Impls>::new();
        fields.optional("impls", impls, &kind, |definition| {
            definition.impls.as_ref()
        });
    }
}

impl Output for Impls {
    fn declare(fields: &mut Shown<'_, Self>) {
        let types = "The structs, enums, unions, traits and type aliases of the walked Rust \
                     files that have this type's name, this one included.";
        fields.required("types_named", types, &Count, |impls| &impls.types_named);
        let elsewhere = "Present when `types_named` is 1: the impls of the name in the other \
                         walked Rust files, by file, then by line. Every inherent impl of the \
                         name, however written, and a trait impl whose self type has no path \
                         before the name (`T`, `&T`, `T<U>`, `dyn T`); one written \
                         `std::io::Error` or `crate::x::T` is not listed. Matched by the name \
                         alone: a generic parameter or a type a `use` renames to it is taken for \
                         it, an impl through a type alias of another name is not found, and an \
                         inherent impl with no member is not listed.";
        let kind = Items {
            item: Nested::<ImplBlock>::new(),
        };
        fields.optional("elsewhere", elsewhere, &kind, |impls| {
            impls.elsewhere.as_ref()
        });
        let omitted = "The impls the page left out of `elsewhere`, every one, when the \
                       definition passes a page with them.";
        fields.optional("omitted", omitted, &Count, |impls| {
            (impls.omitted > 0).then_some(&impls.omitted)
        });
    }
}

impl Output for ImplBlock {
    fn declare(fields: &mut Shown<'_, Self>) {
        let file = "Its file's address.";
        fields.required("file", file, &Str, |block| &block.file);
        let path = "Its path's segments, outermost first: those of what holds it, the type's name, \
                    then a trait impl's `<Trait>`.";
        let segments = Texts;
        fields.required("path", path, &segments, |block| &block.path);
        let first = "A trait impl's first line; an inherent impl's first member's, as the \
                     index holds its members alone.";
        fields.required("first_line", first, &Count, |block| &block.first_line);
        let last = "Its last line; an inherent impl's last member's.";
        fields.required("last_line", last, &Count, |block| &block.last_line);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use serde_json::Value;
    use tempfile::TempDir;

    use super::*;
    use crate::code::{CodeFacts, CodeTree, Resolution, Target};
    use crate::sources::{Imports, NodeKind};
    use crate::store::Decision;
    use crate::store::corpus::Corpus;
    use crate::store::testing::empty_state;
    use crate::tools::result::ToolResult;

    /// Each page of `frame` from the first to the last, each as a call's
    /// text read back: each fits the budget uncut.
    fn pages(frame: &Frame) -> Vec<Value> {
        let mut pages = Vec::new();
        let mut from = None;
        loop {
            let page = page(frame.clone(), from).unwrap();
            let text = ToolResult::structured(to_value(&page)).text().to_owned();
            assert!(text.len() <= MAX_TOOL_RESULT_BYTES, "{}", text.len());
            let read: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(read.get("truncated"), None);
            from = page.next;
            pages.push(read);
            if from.is_none() {
                return pages;
            }
        }
    }

    /// Each decision a range of the file at `path` may list, by name, with
    /// the lines of every span its symbol anchors there resolve to, each
    /// anchor resolved alone. A decision with an anchor on the file whole
    /// or on a directory above it, which no range lists, is left out.
    fn spans(
        facts: &CodeFacts,
        decisions: &BTreeMap<String, Decision>,
        path: &str,
    ) -> Vec<(String, Vec<(usize, usize)>)> {
        let whole = |decision: &Decision| {
            decision.anchors.iter().any(|anchor| {
                let above = format!("{}/", anchor.file());
                anchor.symbol().is_none() && (anchor.file() == path || path.starts_with(&above))
            })
        };
        let ranged = decisions.iter().filter(|(_, decision)| !whole(decision));
        let spanned = ranged.map(|(name, decision)| {
            let on_file = decision
                .anchors
                .iter()
                .filter(|anchor| anchor.file() == path);
            let symbols = on_file.filter(|anchor| anchor.symbol().is_some());
            let spans = symbols.flat_map(|anchor| match facts.resolve(anchor) {
                Resolution::Resolved(Target::Symbol(definitions)) => definitions.lines(),
                _ => Vec::new(),
            });
            (name.clone(), spans.collect())
        });
        spanned.collect()
    }

    /// The decisions of `spans` one of whose spans covers `line`.
    fn covering(spans: &[(String, Vec<(usize, usize)>)], line: usize) -> Vec<String> {
        let covers = |lines: &[(usize, usize)]| {
            lines
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&line))
        };
        let named = spans.iter().filter(|(_, lines)| covers(lines));
        named.map(|(name, _)| name.clone()).collect()
    }

    /// The address of every file of `tree`, its levels walked, with the
    /// unresolved imports its level counts.
    fn files(tree: &CodeTree<'_>) -> Vec<(String, Option<Imports>)> {
        let (mut files, mut pending) = (Vec::new(), vec![None]);
        let state = empty_state();
        while let Some(node) = pending.pop() {
            let level = crate::sources::level_in(tree, &state, node.as_deref()).unwrap();
            for child in level.children() {
                match child.roles.kind {
                    NodeKind::File => files.push((child.address, child.imports)),
                    NodeKind::Directory | NodeKind::Missing => pending.push(Some(child.address)),
                }
            }
        }
        files
    }

    /// The names of the decisions `items` hold, each once.
    fn names<'v>(items: impl IntoIterator<Item = &'v Value>) -> BTreeSet<String> {
        let names = items.into_iter().map(|item| item["decision"].as_str());
        names.map(|name| name.unwrap().to_owned()).collect()
    }

    /// Every walked file's frame of `facts`, its pages walked from `next`
    /// to `next`: each definition listed once in order, every item
    /// counted, the ranges cutting the file's lines with no gap or overlap,
    /// each line's decisions those [`covering`] finds, each decision named
    /// listed once with its choice, and as many unresolved imports as its
    /// level counts, none listed on any page where its level counts its
    /// imports unread. The most pages one frame took.
    fn walk(facts: &CodeFacts, state: &ProjectState) -> usize {
        let tree = CodeTree::of(facts, []);
        let mut most = 0;
        for (address, imports) in files(&tree) {
            let path = address.as_str();
            let frame = crate::sources::frame_in(&tree, state, &address, true).unwrap();
            let pages = pages(&frame);
            let listed = |key: &str| -> Vec<Value> {
                let lists = pages.iter().filter_map(|page| page.get(key));
                let lists = lists.map(|list| list.as_array().unwrap().clone());
                lists.flatten().collect()
            };
            let definitions: Vec<Value> = frame.definitions.iter().map(to_value).collect();
            assert_eq!(listed("definitions"), definitions, "{path}");
            let items = [
                "decisions",
                "on_file",
                "unspanned_anchors",
                "ranges",
                "definitions",
                "unresolved_imports",
            ];
            let total: usize = items.into_iter().map(|key| listed(key).len()).sum();
            assert_eq!(pages[0]["total"], total, "{path}");
            let imports = imports.unwrap();
            let unread = imports.unread_files == 1;
            let absent = |page: &Value| page.get("unresolved_imports").is_none();
            assert!(pages.iter().all(|page| absent(page) == unread), "{path}");
            assert_eq!(
                listed("unresolved_imports").len(),
                imports.unresolved,
                "{path}"
            );
            let ranges = listed("ranges");
            let (on_file, unspanned) = (listed("on_file"), listed("unspanned_anchors"));
            let in_ranges = ranges
                .iter()
                .flat_map(|range| range["decisions"].as_array());
            let named = on_file.iter().chain(&unspanned).chain(in_ranges.flatten());
            let decisions = listed("decisions");
            assert_eq!(names(&decisions), names(named), "{path}");
            assert_eq!(names(&decisions).len(), decisions.len(), "{path}");
            for decision in &decisions {
                let name = decision["decision"].as_str().unwrap();
                assert_eq!(decision["choice"], state.decisions[name].choice, "{path}");
            }
            let spans = spans(facts, &state.decisions, path);
            let mut line = 1;
            for range in &ranges {
                assert_eq!(range["first_line"], line, "{path}");
                let last = range["last_line"].as_u64().unwrap() as usize;
                let names = range["decisions"].as_array().unwrap().iter();
                let names: Vec<String> = names
                    .map(|decision| decision["decision"].as_str().unwrap().to_owned())
                    .collect();
                for at in line..=last {
                    assert_eq!(covering(&spans, at), names, "{path}:{at}");
                }
                line = last + 1;
            }
            assert_eq!(line - 1, frame.line_count.unwrap_or(0), "{path}");
            most = most.max(pages.len());
        }
        most
    }

    #[test]
    fn every_frame_of_this_repository_pages_within_the_budget_its_ranges_as_its_anchors_cover() {
        let (facts, _) = crate::sources::testing::this_repository();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let state = crate::discovery::discover(root)
            .unwrap()
            .load_state()
            .unwrap();

        let most = walk(facts, &state);

        assert!(most > 1, "the largest frame fits one page: {most}");
    }

    /// A corpus file is small, but anchored by many decisions, each
    /// through a symbol or the file.
    #[test]
    fn every_frame_of_a_corpus_project_lists_its_items_once_its_ranges_as_its_anchors_cover() {
        let tmp = TempDir::new().unwrap();
        let store = Corpus::new(Corpus::SIZES[1]).write(tmp.path()).unwrap();
        let state = store.load_state().unwrap();
        let facts = crate::sources::calling_facts(&store, &[]);

        walk(&facts, &state);
    }

    /// A frame of `definitions` and nothing else.
    fn frame(definitions: Vec<FileDefinition>) -> Frame {
        Frame {
            address: "a.rs".to_owned(),
            roles: crate::sources::Roles {
                kind: crate::sources::NodeKind::File,
                place: None,
                doc: None,
                crate_root: None,
                module: None,
                target: None,
            },
            text_given: true,
            line_count: None,
            index_state: IndexState::Indexed,
            cause: None,
            decisions: Vec::new(),
            on_file: Vec::new(),
            unspanned_anchors: Vec::new(),
            ranges: Vec::new(),
            definitions,
            unresolved_imports: Some(Vec::new()),
        }
    }

    /// A struct named `name` with `impls` impls in other files.
    fn definition(name: &str, impls: usize) -> FileDefinition {
        let block = |n: usize| ImplBlock {
            file: format!("{}/{n}.rs", "far".repeat(20)),
            path: vec![name.to_owned()],
            first_line: n,
            last_line: n,
        };
        FileDefinition {
            path: vec![name.to_owned()],
            kind: "struct",
            visibility: None,
            test: false,
            first_line: 1,
            last_line: 1,
            doc: None,
            impls: Some(Impls {
                types_named: 1,
                elsewhere: Some((0..impls).map(block).collect()),
                omitted: 0,
            }),
        }
    }

    #[test]
    fn a_type_that_passes_a_page_alone_is_listed_with_its_impls_left_out_and_counted() {
        let definitions = vec![
            definition("A", 2),
            definition("B", 2000),
            definition("C", 1),
        ];

        let pages = pages(&frame(definitions));

        let shown: Vec<(String, usize, u64)> = pages
            .iter()
            .flat_map(|page| page["definitions"].as_array().unwrap().clone())
            .map(|definition| {
                let impls = &definition["impls"];
                let listed = impls["elsewhere"].as_array().unwrap().len();
                let omitted = impls.get("omitted").map_or(0, |n| n.as_u64().unwrap());
                (
                    definition["path"][0].as_str().unwrap().to_owned(),
                    listed,
                    omitted,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("A".to_owned(), 2, 0),
                ("B".to_owned(), 0, 2000),
                ("C".to_owned(), 1, 0)
            ]
        );
    }

    #[test]
    fn an_item_too_large_for_any_page_is_counted_and_next_names_the_position_after_it() {
        let huge = "x".repeat(MAX_TOOL_RESULT_BYTES);
        let definitions = vec![definition("A", 0), definition(&huge, 0), definition("C", 0)];

        let pages = pages(&frame(definitions));

        let listed: Vec<&str> = pages
            .iter()
            .flat_map(|page| page["definitions"].as_array().unwrap())
            .map(|definition| definition["path"][0].as_str().unwrap())
            .collect();
        assert_eq!(listed, ["A", "C"]);
        assert_eq!(pages[0]["too_large"], 1);
        assert_eq!(pages[0]["total"], 3);
    }

    #[test]
    fn a_page_from_a_position_starts_at_the_item_there() {
        let definitions = vec![definition("A", 0), definition("B", 0)];

        let from_one = page(frame(definitions), Some(1)).unwrap();

        let listed = from_one.frame.definitions.iter();
        let listed: Vec<&str> = listed
            .map(|definition| definition.path[0].as_str())
            .collect();
        assert_eq!(listed, ["B"]);
    }
}
