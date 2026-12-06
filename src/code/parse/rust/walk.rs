//! The walk of tree-sitter-rust's tree that defines each item it holds,
//! from an explicit stack, each node visited once with the container it
//! stands in, the role its attributes give it and its doc ([`index`]),
//! then adds the imports the file's reading names (`imports.rs`).

use std::collections::BTreeSet;

use tree_sitter::Node;

use super::docs;
use super::imports::{self, Regions};
use super::invocations::OwnMacro;
use super::items::{Item, Within};
use super::lexicon::LEXICON;
use super::marks::{self, Marks};
use super::reading::{self, Reading};
use super::reexports::{self, Reexport};
use super::silent;
use crate::code::index::{
    DefinitionKind, FileIndex, IndexFault, Lines, ModuleFile, Role, ScopeId, ScopeTree, Segment,
    SelfType, TestMark, Visibility, What,
};
use crate::code::parse::parser::{self, text_of};
use crate::code::parse::tree_index::TreeIndex;
use crate::code::parse::units::Leaves;

/// The index of `text`, a Rust file, with its doc and its imports. Its
/// hashes leave out the tokens of no meaning (`silent.rs`). One walk of
/// its tokens gives both the units of its hashes and its reading.
pub(in crate::code) fn index(text: &str, scopes: ScopeTree) -> Result<FileIndex, IndexFault> {
    let tree = parser::parse(text, &tree_sitter_rust::LANGUAGE.into())?;
    let silent = silent::silent_tokens(tree.root_node());
    let mut reading = Reading::default();
    let leaves = Leaves::of(&tree, (text, &LEXICON), &silent, |event| {
        reading.take(event, text);
    });
    let mut walk = Walk {
        text,
        build: TreeIndex::new(text, Lines::of(text.as_bytes()), leaves, scopes),
        reexports: Vec::new(),
        regions: Regions::default(),
        module_scopes: BTreeSet::new(),
        macro_modules: BTreeSet::new(),
        textual: Vec::new(),
    };
    walk.run(tree.root_node())?;
    reexports::define(walk.reexports, &mut walk.build, text)?;
    imports::add(&reading, walk.regions, &mut walk.build)?;
    for module in walk.macro_modules {
        walk.build.add_macro_module(module)?;
    }
    if let Some(doc) = docs::first_paragraph(&[], Some(tree.root_node()), text) {
        walk.build.document_file(doc)?;
    }
    Ok(walk.build.finish())
}

/// One walk of a tree, which visits each node once, from an explicit
/// stack: a nesting as deep as the file allows costs no call stack.
struct Walk<'t> {
    text: &'t str,
    build: TreeIndex<'t>,
    /// The leaves of the `pub use`s, defined after the walk, once the
    /// paths of the file's items are all found.
    reexports: Vec<Reexport>,
    /// Where the bytes of its test items and of its inline modules are,
    /// which its imports are read against.
    regions: Regions<'t>,
    /// The scope of each inline module.
    module_scopes: BTreeSet<ScopeId>,
    /// Each module, by its inline module's scope or `None` for the file's
    /// own, that holds a macro invocation as an item.
    macro_modules: BTreeSet<Option<ScopeId>>,
    /// Each block and inline module entered, the textual scope of the
    /// macros it defines, in the order entered.
    textual: Vec<Textual>,
}

/// A block or an inline module as the textual scope of the macros that
/// stand in it: its last byte, the one it stands in, `None` for the file,
/// and whether `#[macro_use]` carries its macros on into that one.
struct Textual {
    end: usize,
    outer: Option<usize>,
    macro_use: bool,
}

/// Nodes whose tokens are no items: an attribute's, a macro body's, a
/// comment's.
const HOLD_NO_ITEMS: [&str; 5] = [
    "attribute_item",
    "inner_attribute_item",
    "token_tree",
    "line_comment",
    "block_comment",
];

/// What a node's children are walked in: the scope of their path (`None`
/// at the file's top), the container they stand in, whether they are test
/// code, and the textual scope of their macros, a place among
/// [`Walk::textual`] or `None` for the file's.
#[derive(Clone, Copy)]
struct Context {
    scope: Option<ScopeId>,
    within: Within,
    role: Role,
    textual: Option<usize>,
}

/// A node to visit: its context, where it starts with the attributes and
/// doc comments before it, what those attributes say, and those nodes.
/// All are known from the parent's walk of its children: asking a node
/// for its previous sibling costs a walk of its parent's children. Its
/// role takes in its own attributes.
struct Visit<'n> {
    node: Node<'n>,
    context: Context,
    start: usize,
    /// What its attributes say: its role is in its context.
    marks: Marks,
    /// The attributes and outer doc comments before it, in order: the
    /// outer part of its doc.
    attached: Vec<Node<'n>>,
}

impl Walk<'_> {
    fn run(&mut self, root: Node<'_>) -> Result<(), IndexFault> {
        let mut stack = vec![Visit {
            node: root,
            context: Context {
                scope: None,
                within: Within::Items,
                role: Role::Code,
                textual: None,
            },
            start: root.start_byte(),
            marks: Marks {
                role: Role::Code,
                test: TestMark::NotTest,
                macro_export: false,
                macro_use: false,
            },
            attached: Vec::new(),
        }];
        while let Some(visit) = stack.pop() {
            let node = visit.node;
            if let Some(inner) = self.visit(&visit)? {
                push_children(&mut stack, node, inner, self.text, &mut self.regions);
            }
        }
        Ok(())
    }

    /// Record what `visit`'s node defines; the context its children are
    /// walked in, or `None` when they hold no item.
    fn visit(&mut self, visit: &Visit<'_>) -> Result<Option<Context>, IndexFault> {
        let Visit { node, context, .. } = *visit;
        if let Some(item) = Item::of_node(node.kind()) {
            let inner = self.define_named(visit, item)?;
            return Ok(item.holds_items().then_some(inner));
        }
        Ok(match node.kind() {
            "impl_item" => Some(self.enter_impl(visit)?),
            "macro_definition" => {
                self.define_macro(visit)?;
                None
            }
            "use_declaration" => {
                let leaves = reexports::held(node, context.scope, context.role, self.text);
                self.reexports.extend(leaves);
                None
            }
            "macro_invocation" => {
                let module = context.scope;
                if module.is_none_or(|scope| self.module_scopes.contains(&scope)) {
                    self.macro_modules.insert(module);
                }
                Some(context)
            }
            "block" => {
                self.note_block_items(node);
                let textual = self.enter_textual(node, context.textual, false);
                Some(Context { textual, ..context })
            }
            "foreign_mod_item" => Some(Context {
                within: Within::Items,
                ..context
            }),
            kind if HOLD_NO_ITEMS.contains(&kind) => None,
            // Every other node, an expression or a block, may hold items.
            _ => Some(context),
        })
    }

    /// Define the item `node` under its `name`, and return the context of
    /// what it holds. An inner attribute of its body (`mod m {
    /// #![cfg(test)] }`) is the item's.
    fn define_named(&mut self, visit: &Visit<'_>, item: Item) -> Result<Context, IndexFault> {
        let Visit {
            node, mut context, ..
        } = *visit;
        let body = node.child_by_field_name("body");
        context.role = self.held_role(visit, body);
        if item.takes_generics() {
            self.note_generics(node);
        }
        let own = marks::visibility_of(node, self.text);
        let (kind, inner_within) = item.kind(context.within, own);
        let Some(name) = node.child_by_field_name("name") else {
            return Ok(context);
        };
        let name = text_of(name, self.text);
        let segment = vec![Segment::of_rust(name)];
        let scope = self.build.scopes.enter(context.scope, segment)?;
        if name != "_" {
            let test = if kind.is_function() {
                visit.marks.test
            } else {
                TestMark::NotTest
            };
            let what = What {
                test,
                ..What::new(kind, context.role, context.within.visibility(own))
            };
            let doc = docs::first_paragraph(&visit.attached, body, self.text);
            self.build
                .define(scope, visit.start..node.end_byte(), what, doc)?;
        }
        let textual = match item {
            Item::Module => self.add_module(scope, context, visit, body)?,
            _ => context.textual,
        };
        Ok(Context {
            scope: Some(scope),
            within: inner_within,
            textual,
            ..context
        })
    }

    /// Enter `node`, a block or an inline module standing in the textual
    /// scope at `outer`, whose macros `macro_use` carries on; its place.
    fn enter_textual(
        &mut self,
        node: Node<'_>,
        outer: Option<usize>,
        macro_use: bool,
    ) -> Option<usize> {
        self.textual.push(Textual {
            end: node.end_byte(),
            outer,
            macro_use,
        });
        Some(self.textual.len() - 1)
    }

    /// The last byte of the textual scope at `at`, `#[macro_use]` carrying
    /// it out of each module it marks: the file's end for the file's.
    fn textual_end(&self, at: Option<usize>) -> usize {
        let mut at = at;
        while let Some(textual) = at.and_then(|at| self.textual.get(at))
            && textual.macro_use
        {
            at = textual.outer;
        }
        at.and_then(|at| self.textual.get(at))
            .map_or(self.text.len(), |textual| textual.end)
    }

    /// Note the name of each item `block` holds, which a path in the
    /// block may name in place of a child module of the same name.
    fn note_block_items(&mut self, block: Node<'_>) {
        let mut cursor = block.walk();
        for item in block.named_children(&mut cursor) {
            let (Some(kind), Some(name)) =
                (Item::of_node(item.kind()), item.child_by_field_name("name"))
            else {
                continue;
            };
            let name = text_of(name, self.text);
            self.regions.add_bound(name, block.byte_range());
            if kind.names_a_type() {
                self.regions.add_own(name, block.byte_range());
            }
        }
    }

    /// Note the name of each generic parameter of `item` but a lifetime,
    /// which a path in the item may name in place of a child module of the
    /// same name.
    fn note_generics(&mut self, item: Node<'_>) {
        let Some(parameters) = reading::type_parameters(item) else {
            return;
        };
        let mut cursor = parameters.walk();
        for parameter in parameters.named_children(&mut cursor) {
            let name = parameter.child_by_field_name("name");
            if let Some(name) = name.filter(|_| parameter.kind() != "lifetime_parameter") {
                let name = text_of(name, self.text);
                self.regions.add_bound(name, item.byte_range());
                // A `const` parameter is a value, no type.
                if parameter.kind() != "const_parameter" {
                    self.regions.add_own(name, item.byte_range());
                }
            }
        }
    }

    /// The role of what `visit`'s item holds: its own, or test code where
    /// an inner attribute of its body `body` makes it, the item then noted
    /// as test code where what holds it is not.
    fn held_role(&mut self, visit: &Visit<'_>, body: Option<Node<'_>>) -> Role {
        let role = visit.context.role;
        let Some(body) = body else {
            return role;
        };
        let held = marks::inner_role(body, role, self.text);
        if held != role {
            self.regions.add_test(visit.start..visit.node.end_byte());
        }
        held
    }

    /// Add `scope`, of a module that `visit` declares in `context`, its
    /// role the module's: a module of this file where it has a `body`, the
    /// textual scope of its macros, else (`mod name;`) one whose items are
    /// in a file of its own, with the files its attributes name
    /// ([`marks::module_paths`]). The textual scope of what it holds.
    fn add_module(
        &mut self,
        scope: ScopeId,
        context: Context,
        visit: &Visit<'_>,
        body: Option<Node<'_>>,
    ) -> Result<Option<usize>, IndexFault> {
        if body.is_some() {
            self.regions.add_module(visit.node.start_byte(), scope);
            self.module_scopes.insert(scope);
            let macro_use = visit.marks.macro_use;
            return Ok(self.enter_textual(visit.node, context.textual, macro_use));
        }
        let (path, cfg_paths, own) = marks::module_paths(&visit.attached, self.text);
        let cfg_paths = cfg_paths
            .into_iter()
            .map(|(path, of)| (path, context.role.or(of)));
        self.build.add_module_file(ModuleFile {
            scope,
            role: context.role.or(own),
            path,
            cfg_paths: cfg_paths.collect(),
            macro_use: visit.marks.macro_use,
        })?;
        Ok(context.textual)
    }

    /// Define a `macro_rules!` macro, noted in scope from its end to its
    /// textual scope's. A macro is private to its module and those below
    /// unless an attribute exports it.
    fn define_macro(&mut self, visit: &Visit<'_>) -> Result<(), IndexFault> {
        let Some(name) = visit.node.child_by_field_name("name") else {
            return Ok(());
        };
        let name = text_of(name, self.text);
        let end = visit.node.end_byte();
        self.regions.add_macro(OwnMacro {
            // As an invocation's token reads it.
            name: name.strip_prefix("r#").unwrap_or(name),
            role: visit.context.role,
            scope: end..self.textual_end(visit.context.textual).max(end),
        });
        let name = vec![Segment::of_rust(name)];
        let scope = self.build.scopes.enter(visit.context.scope, name)?;
        let visibility = match visit.marks.macro_export {
            true => Visibility::Public,
            false => Visibility::Private,
        };
        let what = What::new(DefinitionKind::Macro, visit.context.role, Some(visibility));
        let doc = docs::first_paragraph(&visit.attached, None, self.text);
        self.build
            .define(scope, visit.start..visit.node.end_byte(), what, doc)
    }

    /// An `impl`'s context: the type's segment, then the trait's for a
    /// trait impl, which is itself a definition.
    fn enter_impl(&mut self, visit: &Visit<'_>) -> Result<Context, IndexFault> {
        let Visit {
            node,
            context,
            start,
            ref attached,
            ..
        } = *visit;
        let Some(self_type) = node.child_by_field_name("type") else {
            return Ok(context);
        };
        self.note_generics(node);
        let (type_segment, written) = type_segment(self_type, &self.build);
        Ok(match node.child_by_field_name("trait") {
            Some(trait_node) => {
                let trait_segment =
                    Segment::of_trait(&self.build.spelled(&trait_node.byte_range()));
                let scope = self
                    .build
                    .scopes
                    .enter(context.scope, vec![type_segment, trait_segment])?;
                let what = What::trait_impl(context.role, written);
                let body = node.child_by_field_name("body");
                let doc = docs::first_paragraph(attached, body, self.text);
                self.build
                    .define(scope, start..node.end_byte(), what, doc)?;
                Context {
                    scope: Some(scope),
                    within: Within::TraitImpl,
                    ..context
                }
            }
            None => Context {
                scope: Some(self.build.scopes.enter(context.scope, vec![type_segment])?),
                within: Within::Impl,
                ..context
            },
        })
    }
}

/// The attributes and outer doc comments right before a child: where the
/// first starts, what the attributes say, and the nodes of both.
struct Leading<'n> {
    start: usize,
    marks: Marks,
    attached: Vec<Node<'n>>,
}

impl Leading<'_> {
    /// The run that starts at byte `start` of a node whose inner
    /// attributes give its children `role`.
    const fn starting_at(start: usize, role: Role) -> Self {
        Self {
            start,
            marks: Marks {
                role,
                test: TestMark::NotTest,
                macro_export: false,
                macro_use: false,
            },
            attached: Vec::new(),
        }
    }
}

/// Push the named children of `node` to visit in `context`, each with
/// where it starts: at the first of the attributes and outer doc comments
/// right before it; each with the role its attributes give it, and an
/// inner `#![cfg(test)]` gives every child; and each with those nodes. A
/// child that is test code where `node`'s children are not is noted in
/// `regions`.
fn push_children<'n>(
    stack: &mut Vec<Visit<'n>>,
    node: Node<'n>,
    context: Context,
    text: &str,
    regions: &mut Regions<'_>,
) {
    let inner_role = marks::inner_role(node, context.role, text);
    let children: Vec<Node<'n>> = node.named_children(&mut node.walk()).collect();
    let mut leading: Option<Leading<'n>> = None;
    for child in children {
        let attribute = child.kind() == "attribute_item";
        let comment = matches!(child.kind(), "line_comment" | "block_comment");
        let doc = comment && child.child_by_field_name("outer").is_some();
        // A plain comment between an attribute and its item is neither:
        // the attributes before it still mark the item after it.
        if comment && !doc && leading.is_some() {
            continue;
        }
        let mut run = leading
            .take()
            .unwrap_or_else(|| Leading::starting_at(child.start_byte(), inner_role));
        if attribute {
            run.marks = run.marks.and(marks::attribute_item_marks(child, text));
        }
        let (start, marks) = (run.start, run.marks);
        let attached = match attribute || doc {
            true => {
                run.attached.push(child);
                leading = Some(run);
                Vec::new()
            }
            false => run.attached,
        };
        if leading.is_none() && marks.role != context.role {
            regions.add_test(start..child.end_byte());
        }
        stack.push(Visit {
            node: child,
            context: Context {
                role: marks.role,
                within: child_within(node, child, context.within),
                ..context
            },
            start,
            marks,
            attached,
        });
    }
}

/// The container `child` of `node` stands in, `within` that of `node`'s
/// children: a variant's discriminant is an expression, so an item in it
/// is visible as its own modifier says, not as the enum.
fn child_within(node: Node<'_>, child: Node<'_>, within: Within) -> Within {
    match node.kind() == "enum_variant" && !child.kind().ends_with("field_declaration_list") {
        true => Within::Items,
        false => within,
    }
}

/// The segment an `impl` gives its type: the last name of its path, its
/// generics and references dropped; a type with no name (a tuple, an
/// array) whole. It is spelled from the tokens its hash holds, so no
/// comment and no trailing comma rustfmt adds is part of it. And how the
/// type is written: qualified when its path has a segment before that name.
fn type_segment(mut node: Node<'_>, build: &TreeIndex<'_>) -> (Segment, SelfType) {
    let mut written = SelfType::Bare;
    loop {
        let inner = match node.kind() {
            "generic_type" | "reference_type" | "pointer_type" => node.child_by_field_name("type"),
            "scoped_type_identifier" => {
                written = SelfType::Qualified;
                node.child_by_field_name("name")
            }
            "dynamic_type" => node.child_by_field_name("trait"),
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => break,
        }
    }
    (
        Segment::of_rust(&build.spelled(&node.byte_range())),
        written,
    )
}
