//! What a page of `map` shows of each child and of the level's holder,
//! declared once for the output schema and the JSON. What a node is
//! beside its path, a crate's root, a module or a target's root, is a key
//! present on the nodes that are it.

use crate::sources::{
    self, CargoTarget, Child, CrateRole, CrateStanding, DecisionCounts, Definitions, Dependencies,
    Dependency, DependencyCounts, Doc, Edges, EndpointKind, FilePlace, ForbiddenNames,
    ImportCounts, Imports, Lines, ModuleRole, NodeKind, OutsideEdge, Roles, SiblingEdge, Weights,
};
use crate::tools::spec::output::{Bool, Count, Items, Nested, Str, Tag, Texts};
use crate::tools::spec::{Output, Shown};

impl Output for Child {
    fn declare(fields: &mut Shown<'_, Self>) {
        let address = "Its address, its path from the code root: `node` set to it lists the \
                       nodes it holds.";
        fields.required("address", address, &Str, |child| &child.address);
        declare_roles(fields, |child| &child.roles);
        declare_sums(fields);
        let undecided = "Present when the rule that governs a decision ever accepted judges a \
                         node at or below it whose own code names a node the index cannot \
                         tell: an unread or refused file, a language whose imports are not \
                         read, a name that does not resolve.";
        fields.optional("undecided", undecided, &Bool, |child| {
            child.undecided.then_some(&child.undecided)
        });
        let forbidden = "Present when the files at or below it write a name that breaks the \
                         rule that governs a decision ever accepted, or files outside it write \
                         one of a node at or below it, each name judged on the node it names \
                         before any re-export is followed. Both children of a forbidden edge \
                         carry it.";
        let kind = Nested::<ForbiddenNames>::new();
        fields.optional("forbidden", forbidden, &kind, |child| {
            child.forbidden.as_ref()
        });
        let edges = "The links of the files at or below it to the other children of the level \
                     and to nodes outside it.";
        let kind = Nested::<Edges>::new();
        fields.required("edges", edges, &kind, |child| &child.edges);
    }
}

impl Output for Roles {
    fn declare(fields: &mut Shown<'_, Self>) {
        declare_roles(fields, |roles| roles);
    }
}

/// The fields of what a node is beside its path, `roles` giving them of a
/// value of `T`.
pub(super) fn declare_roles<T>(fields: &mut Shown<'_, T>, roles: impl Fn(&T) -> &Roles + Copy) {
    let kind = Tag {
        all: &NodeKind::ALL,
        name: NodeKind::as_str,
    };
    let about = "`directory` or `file`, as on disk; `missing`: a path an anchor names where \
                 nothing is, or a directory above one where nothing is either.";
    fields.required("kind", about, &kind, move |value| &roles(value).kind);
    let place = Tag {
        all: &FilePlace::ALL,
        name: FilePlace::as_str,
    };
    let about = "Present on a walked Rust file at no module path alone, saying why; one at \
                 its module has `module`. `unreached`: one no target's mod declarations \
                 reach; `unresolved_several`: one reached at two or more module paths; \
                 `unresolved_in_item`: one a mod inside a function or another item declares; \
                 `unresolved_two_files`: one declared where both name.rs and name/mod.rs are.";
    fields.optional("place", about, &place, move |value| {
        roles(value).place.as_ref()
    });
    let doc = "The first paragraph of the doc the index holds of a file, or of a directory \
               module's own file when it has one alone.";
    let kind = Nested::<Doc>::new();
    fields.optional("doc", doc, &kind, move |value| roles(value).doc.as_ref());
    declare_role_keys(fields, roles);
}

/// The fields of the roles a node may have, `roles` giving them of a value
/// of `T`: a crate's root, a module, a target's root.
fn declare_role_keys<T>(fields: &mut Shown<'_, T>, roles: impl Fn(&T) -> &Roles + Copy) {
    let about = "Present on a directory that holds a walked Cargo.toml alone: the crate whose \
                 root it is.";
    let kind = Nested::<CrateRole>::new();
    fields.optional("crate", about, &kind, move |value| {
        roles(value).crate_root.as_ref()
    });
    let about = "Present on a Rust module alone: a file at its module path, or the directory \
                 whose files its mod declarations name.";
    let kind = Nested::<ModuleRole>::new();
    fields.optional("module", about, &kind, move |value| {
        roles(value).module.as_ref()
    });
    let target = Tag {
        all: &CargoTarget::ALL,
        name: CargoTarget::as_str,
    };
    let about = "Present on the root file of a cargo target alone, as cargo finds it without \
                 a manifest table: the target's kind.";
    fields.optional("target", about, &target, move |value| {
        roles(value).target.as_ref()
    });
}

/// The fields of a [`Child`] that sum what lies in and under it.
fn declare_sums(fields: &mut Shown<'_, Child>) {
    let lines = "The lines of the files the walk reaches at or below it; absent, as \
                 `definitions` and `imports` are, where no such file is, whose lines are \
                 unknown.";
    let kind = Nested::<Lines>::new();
    fields.optional("lines", lines, &kind, |child| child.lines.as_ref());
    let definitions = "The definitions the index holds of the files the walk reaches at or \
                       below it.";
    let kind = Nested::<Definitions>::new();
    fields.optional("definitions", definitions, &kind, |child| {
        child.definitions.as_ref()
    });
    let decisions = "The decisions anchored in it, each once: one of whose anchors names its \
                     path or a path below it.";
    let kind = Nested::<DecisionCounts>::new();
    fields.required("decisions", decisions, &kind, |child| &child.decisions);
    let imports = "The imports of the files the walk reaches at or below it.";
    let kind = Nested::<Imports>::new();
    fields.optional("imports", imports, &kind, |child| child.imports.as_ref());
}

impl Output for CrateRole {
    fn declare(fields: &mut Shown<'_, Self>) {
        let name = "Its package name, when its manifest is read and names one.";
        fields.optional("name", name, &Str, |role| role.name.as_deref());
        let standing = Tag {
            all: &CrateStanding::ALL,
            name: CrateStanding::as_str,
        };
        let about = "`member`: a package in a workspace, or in none and named by no walked \
                     crate outside its own directory, the project's own; `path_dependency`: a \
                     package in no workspace that a walked crate outside its own directory \
                     names; `workspace`: a virtual workspace's root; `not_a_manifest`: a \
                     Cargo.toml with neither a `[package]` nor a `[workspace]`, which cargo \
                     refuses; `unread`: its manifest has no index (a syntax error, a file past \
                     its size), so its name, standing and dependencies are unknown.";
        fields.required("standing", about, &standing, |role| &role.standing);
        let dependencies = "Its path and workspace dependencies, by the table of its manifest \
                            that states them, when its manifest is read.";
        let kind = Nested::<Dependencies>::new();
        fields.optional("dependencies", dependencies, &kind, |role| {
            role.dependencies.as_ref()
        });
    }
}

impl Output for Dependencies {
    fn declare(fields: &mut Shown<'_, Self>) {
        let kind = Items {
            item: Nested::<Dependency>::new(),
        };
        fields.required("normal", "`[dependencies]`.", &kind, |tables| {
            &tables.normal
        });
        fields.required("dev", "`[dev-dependencies]`.", &kind, |tables| &tables.dev);
        fields.required("build", "`[build-dependencies]`.", &kind, |tables| {
            &tables.build
        });
        let omitted = "The dependencies the page left out of the tables, every one, when the \
                       crate passes a page with them.";
        fields.optional("omitted", omitted, &Count, |tables| {
            (tables.omitted > 0).then_some(&tables.omitted)
        });
    }
}

impl Output for Dependency {
    fn declare(fields: &mut Shown<'_, Self>) {
        let endpoint = Tag {
            all: &EndpointKind::ALL,
            name: EndpointKind::as_str,
        };
        let about = "`crate`: a crate of the tree; `unwalked`: a path whose directory holds no \
                     walked manifest; `no_workspace_root`: a workspace dependency of a crate \
                     with no workspace root the walked manifests show; `not_in_workspace`: a \
                     workspace dependency its root does not name.";
        fields.required("endpoint", about, &endpoint, |dependency| {
            &dependency.endpoint
        });
        let value = "For `crate` the address of the crate's directory; for `unwalked` the path \
                     as the manifest writes it; for the other two the dependency's name.";
        fields.required("value", value, &Str, |dependency| &dependency.value);
    }
}

impl Output for ModuleRole {
    fn declare(fields: &mut Shown<'_, Self>) {
        let path = "Its module path, its segments outermost first, where the node's path from \
                    its root module's directory does not spell it: a file a `#[path]` brings, \
                    or one in a directory of another name.";
        fields.optional("path", path, &Texts, |module| module.path.as_ref());
    }
}

impl Output for Edges {
    fn declare(fields: &mut Shown<'_, Self>) {
        let siblings = "To each other child of the level, in its order: the links from the \
                        files at or below this child into the files at or below that one.";
        let kind = Items {
            item: Nested::<SiblingEdge>::new(),
        };
        fields.required("siblings", siblings, &kind, |edges| &edges.siblings);
        let outside = "Each node outside the level that a link of the files at or below this \
                       child runs to or from, by address: the node the far end lies in at the \
                       level that shows both ends, where that link is an edge.";
        let kind = Items {
            item: Nested::<OutsideEdge>::new(),
        };
        fields.required("outside", outside, &kind, |edges| &edges.outside);
        let omitted = "The items the page left out of `siblings` and `outside`, every one, when \
                       the child passes a page with them: the siblings that carry \
                       `forbidden_names` are kept unless the child passes a page with them \
                       alone.";
        fields.optional("omitted", omitted, &Count, |edges| {
            (edges.omitted > 0).then_some(&edges.omitted)
        });
        let forbidden = "Of `omitted`, the siblings that carry `forbidden_names`.";
        fields.optional("omitted_forbidden", forbidden, &Count, |edges| {
            (edges.omitted_forbidden > 0).then_some(&edges.omitted_forbidden)
        });
    }
}

impl Output for SiblingEdge {
    fn declare(fields: &mut Shown<'_, Self>) {
        let to = "The address of the child they go to.";
        fields.required("to", to, &Str, |edge| &edge.to);
        declare_weights(fields, |edge| &edge.weights);
        let forbidden = "Present when names the files at or below this child write break the \
                         rule that governs a decision ever accepted, each judged on the node \
                         it names, before any re-export is followed, that node at or below \
                         the other child: how many, each once however many rules it breaks. \
                         The edge then runs where the offending line points, with no link \
                         summed where no import resolves this way.";
        fields.optional("forbidden_names", forbidden, &Count, |edge| {
            (edge.forbidden_names > 0).then_some(&edge.forbidden_names)
        });
    }
}

// The schema states the bound in words.
const _: () = assert!(
    sources::MAX_FORBIDDEN_DECISIONS == 10,
    "the `decisions` description names ten"
);

impl Output for ForbiddenNames {
    fn declare(fields: &mut Shown<'_, Self>) {
        let names = "The forbidden names the files at or below it write, each once however \
                     many rules it breaks; `trurlic check` lists each with its file and line.";
        fields.required("names", names, &Count, |forbidden| &forbidden.names);
        let named = "The forbidden names files outside it write of a node at or below it.";
        fields.required("named", named, &Count, |forbidden| &forbidden.named);
        let decisions = "The first ten decisions whose rules those names break, by name.";
        fields.required("decisions", decisions, &Texts, |forbidden| {
            &forbidden.decisions
        });
        let omitted = "The decisions `decisions` leaves out.";
        fields.optional("omitted", omitted, &Count, |forbidden| {
            (forbidden.omitted > 0).then_some(&forbidden.omitted)
        });
    }
}

impl Output for OutsideEdge {
    fn declare(fields: &mut Shown<'_, Self>) {
        let node = "The address of the node outside the level.";
        fields.required("node", node, &Str, |edge| &edge.node);
        let kind = Nested::<Weights>::new();
        let uses = "The links from the child into it, when there is one.";
        fields.optional("uses", uses, &kind, |edge| edge.uses.as_ref());
        let used_by = "The links from it into the child, when there is one.";
        fields.optional("used_by", used_by, &kind, |edge| edge.used_by.as_ref());
    }
}

impl Output for Weights {
    fn declare(fields: &mut Shown<'_, Self>) {
        declare_weights(fields, |weights| weights);
    }
}

/// The fields of the links between two nodes, `weights` giving them of a
/// value of `T`.
fn declare_weights<T>(fields: &mut Shown<'_, T>, weights: impl Fn(&T) -> &Weights + Copy) {
    let imports = "The Rust imports behind them that resolve into a file, when there is one.";
    let kind = Nested::<ImportCounts>::new();
    fields.optional("imports", imports, &kind, move |value| {
        weights(value).imports.as_ref()
    });
    let dependencies = "The crate dependencies behind them, from a manifest to a manifest, \
                        one a kind, when there is one.";
    let kind = Nested::<DependencyCounts>::new();
    fields.optional("dependencies", dependencies, &kind, move |value| {
        weights(value).dependencies.as_ref()
    });
    let targets = "The roots of the cargo targets behind them that use their package's \
                   library, the far end, when there is one.";
    fields.optional("targets", targets, &Count, move |value| {
        weights(value).targets.as_ref()
    });
}

impl Output for ImportCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        let count = "The dependency imports: every import but a re-export. 0 for re-exports \
                     alone.";
        fields.required("count", count, &Count, |imports| &imports.count);
        let reexports = "The re-exports: `use`s a visibility opens, which are no dependency.";
        fields.required("reexports", reexports, &Count, |imports| &imports.reexports);
        let test_only = "Whether every one of them, dependency or re-export, is test code.";
        fields.required("test_only", test_only, &Bool, |imports| &imports.test_only);
    }
}

impl Output for DependencyCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("normal", "Of `[dependencies]`.", &Count, |counts| {
            &counts.normal
        });
        fields.required("dev", "Of `[dev-dependencies]`.", &Count, |counts| {
            &counts.dev
        });
        fields.required("build", "Of `[build-dependencies]`.", &Count, |counts| {
            &counts.build
        });
    }
}

impl Output for Doc {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("text", "The paragraph, on one line.", &Str, |doc| &doc.text);
        let cut = "Whether the paragraph runs on past `text`, the bytes of it the index \
                   holds.";
        fields.required("cut", cut, &Bool, |doc| &doc.cut);
    }
}

impl Output for Lines {
    fn declare(fields: &mut Shown<'_, Self>) {
        let counted = "The lines of the files whose bytes were read.";
        fields.required("counted", counted, &Count, |lines| &lines.counted);
        let unread = "The files none of whose bytes were read (of a kind no resolver reads, \
                      data or prose no anchor names, past the size a source file may have, \
                      unreadable), whose lines `counted` leaves out. A file of a kind no \
                      resolver reads counts here and never in `imports.unread_files`.";
        fields.required("unread_files", unread, &Count, |lines| &lines.unread_files);
    }
}

impl Output for Imports {
    fn declare(fields: &mut Shown<'_, Self>) {
        let unresolved = "The Rust imports that resolve to no file, re-exports included; a \
                          file's frame lists each.";
        fields.required("unresolved", unresolved, &Count, |imports| {
            &imports.unresolved
        });
        let unread = "The files whose imports the index does not read: of Python, \
                      TypeScript, JavaScript, C or C++, and a Rust file or a `Cargo.toml` \
                      with no index. `unresolved` leaves their imports out and `edges` do \
                      not show them. A file of data, of prose or of a kind no resolver reads \
                      is not counted: the index counts no import of it and no rule judges it, \
                      and one none of whose bytes were read counts in `lines.unread_files`.";
        fields.required("unread_files", unread, &Count, |imports| {
            &imports.unread_files
        });
    }
}

impl Output for Definitions {
    fn declare(fields: &mut Shown<'_, Self>) {
        let all = "Every definition, test code included.";
        fields.required("all", all, &Count, |definitions| &definitions.all);
        let non_test = "The definitions neither marked test code nor in a file that is.";
        fields.required("non_test", non_test, &Count, |definitions| {
            &definitions.non_test
        });
        let unindexed = "The files with no index (unread, not UTF-8, too large or too complex \
                         to index), whose definitions both counts leave out.";
        fields.required("unindexed_files", unindexed, &Count, |definitions| {
            &definitions.unindexed_files
        });
    }
}

impl Output for DecisionCounts {
    fn declare(fields: &mut Shown<'_, Self>) {
        fields.required("total", "The decisions.", &Count, |counts| &counts.total);
        fields.required("proposed", "Of them, the proposed.", &Count, |counts| {
            &counts.proposed
        });
        let asks_first = "Of the proposed, those that ask the owner first, as a listed \
                          decision's `asks_first` says.";
        fields.required("asks_first", asks_first, &Count, |counts| {
            &counts.asks_first
        });
        let revised = "Of the proposed, the revisions of accepted decisions; one that also asks \
                       first is counted under each.";
        fields.required("revised", revised, &Count, |counts| &counts.revised);
        let not_resolving = "Of them, the decisions with an anchor that does not resolve in this \
                             tree, whatever their status: missing on a decision ever accepted, \
                             malformed or ambiguous; or with an entry of the rule that governs \
                             one ever accepted that holds no file the walk takes. A count of decisions, each \
                             once, as the counts beside it are.";
        fields.required("decisions_not_resolving", not_resolving, &Count, |counts| {
            &counts.decisions_not_resolving
        });
        let broken = "Of them, the decisions broken, whatever their status: ever accepted, \
                      and a name breaks the rule that governs them, which `trurlic check` \
                      fails on.";
        fields.required("broken", broken, &Count, |counts| &counts.broken);
    }
}
