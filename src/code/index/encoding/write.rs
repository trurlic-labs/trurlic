//! Writing an index's entry, and measuring what each part of it costs.

use crate::code::index::file::{
    Binders, Definition, Doc, FileIndex, IndexFault, Indexed, ModuleFile, RustFacts,
};
use crate::code::index::import::{
    Before, Binds, FirstStep, Import, ImportKind, Invocation, Lead, LocalBinding, LocalBound,
    PathStep, ReadFrom,
};
use crate::code::index::kinds::Role;
use crate::code::index::manifest::{
    Dependency, DependencySource, Manifest, Package, PackageEdition, Target, TargetKind,
    WorkspaceDependency,
};
use crate::code::index::scope::{Scope, ScopeId};
use crate::code::index::span::{Span, SpanHash};
use crate::code::index::symbol::Segment;

use super::codes::{
    WORKSPACE_EDITION, dependency_kind_code, doc_code, edition_code, kind_code, role_code,
    self_type_code, target_kind_code, test_mark_code, visibility_code,
};
use super::room::{DEPTH_BYTES, block};

/// The bytes of `indexed`.
pub(crate) fn encode(indexed: &Indexed) -> Vec<u8> {
    let mut out = Writer(Vec::new());
    match indexed {
        Ok(index) => {
            out.byte(0);
            out.index(index);
        }
        Err(IndexFault::NotUtf8 { at }) => {
            out.byte(1);
            out.number(*at);
        }
        Err(IndexFault::Syntax { at }) => {
            out.byte(2);
            out.number(*at);
        }
        Err(IndexFault::TooComplex) => out.byte(3),
        Err(IndexFault::TooDeep) => out.byte(4),
        Err(IndexFault::Grammar) => out.byte(5),
        Err(IndexFault::TooLarge { bytes, max }) => {
            out.byte(6);
            out.number(*bytes);
            out.number(*max);
        }
        Err(IndexFault::TooManyIndentations { max }) => {
            out.byte(7);
            out.number(*max);
        }
    }
    out.0
}

/// What each part of an index costs in an entry, as [`encode`] writes it
/// and a read charges it: its bytes, its slot in its collection, and each
/// heap block it owns as the allocator takes it ([`block`]). A scope adds
/// the depth a read keeps beside it.
pub(in crate::code) struct Measure;

impl Measure {
    pub(in crate::code::index) fn scope(parent: Option<ScopeId>, name: &[Segment]) -> usize {
        Self::of(size_of::<Scope>() + DEPTH_BYTES, |out| {
            out.scope_entry(parent, name);
        })
    }

    /// `definition`, which comes after one of span `previous` in the entry.
    pub(in crate::code::index) fn definition(
        definition: &Definition,
        previous: Option<Span>,
    ) -> usize {
        Self::of(size_of::<Definition>(), |out| {
            out.definition(definition, previous);
        })
    }

    /// `module`, each of its `cfg_attr` paths a value of its collection.
    pub(in crate::code::index) fn module_file(module: &ModuleFile) -> usize {
        let slots = module
            .cfg_paths
            .len()
            .saturating_mul(size_of::<(String, Role)>());
        Self::of(size_of::<ModuleFile>().saturating_add(slots), |out| {
            out.module_file(module);
        })
    }

    /// `manifest`, each of its targets, discovered kinds, dependencies and
    /// excluded paths a value of its collection.
    pub(in crate::code::index) fn manifest(manifest: &Manifest) -> usize {
        let package = manifest.package.as_ref();
        let targets = package.map_or(0, |package| package.targets.len());
        let discovery = package.map_or(0, |package| package.discovery.len());
        let dependencies = package.map_or(0, |package| package.dependencies.len());
        let workspace = manifest.workspace.as_ref();
        let inherited = workspace.map_or(0, |workspace| workspace.dependencies.len());
        let excluded = workspace.map_or(0, |workspace| workspace.exclude.len());
        let slots = targets
            .saturating_mul(size_of::<Target>())
            .saturating_add(discovery.saturating_mul(size_of::<(TargetKind, bool)>()))
            .saturating_add(dependencies.saturating_mul(size_of::<Dependency>()))
            .saturating_add(inherited.saturating_mul(size_of::<WorkspaceDependency>()))
            .saturating_add(excluded.saturating_mul(size_of::<String>()));
        Self::of(slots, |out| out.manifest(manifest))
    }

    pub(in crate::code::index) fn step(step: &PathStep) -> usize {
        Self::of(size_of::<PathStep>(), |out| out.step(step))
    }

    pub(in crate::code::index) fn macro_module(module: Option<ScopeId>) -> usize {
        Self::of(size_of::<Option<ScopeId>>(), |out| out.scope(module))
    }

    pub(in crate::code::index) fn import(import: &Import) -> usize {
        Self::of(size_of::<Import>(), |out| out.import(import))
    }

    pub(in crate::code::index) fn invocation(invocation: &Invocation) -> usize {
        Self::of(size_of::<Invocation>(), |out| out.invocation(invocation))
    }

    /// The box a file's [`Binders`] take, once.
    pub(in crate::code::index) fn binders() -> usize {
        Self::of(0, |out| out.0.own(size_of::<Binders>()))
    }

    pub(in crate::code::index) fn local_scope(outer: Option<usize>) -> usize {
        Self::of(size_of::<Option<usize>>(), |out| out.outer(outer))
    }

    pub(in crate::code::index) fn local_binding(binding: &LocalBinding) -> usize {
        Self::of(size_of::<LocalBinding>(), |out| out.local_binding(binding))
    }

    pub(in crate::code::index) fn first_step(first: FirstStep) -> usize {
        Self::of(size_of::<FirstStep>(), |out| out.first_step(first))
    }

    /// A file's doc, whose code the entry's overhead holds.
    pub(in crate::code::index) fn file_doc(doc: &Doc) -> usize {
        Self::of(0, |out| out.doc(Some(doc)))
    }

    /// The cost of the part `write` writes, a value of `slot` bytes in its
    /// collection.
    fn of(slot: usize, write: impl FnOnce(&mut Writer<Cost>)) -> usize {
        let mut out = Writer(Cost(slot));
        write(&mut out);
        out.0.0
    }
}

/// Where a [`Writer`] puts its bytes: an entry, or their cost.
pub(in crate::code) trait Sink {
    fn put(&mut self, bytes: &[u8]);

    /// Note a heap block of `requested` bytes the value written owns.
    fn own(&mut self, requested: usize);
}

impl Sink for Vec<u8> {
    fn put(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }

    fn own(&mut self, _requested: usize) {}
}

/// The cost of what a writer would write: its bytes, and each block.
struct Cost(usize);

impl Sink for Cost {
    fn put(&mut self, bytes: &[u8]) {
        self.0 = self.0.saturating_add(bytes.len());
    }

    fn own(&mut self, requested: usize) {
        self.0 = self.0.saturating_add(block(requested));
    }
}

/// A writer of an entry's bytes, or of their cost.
pub(in crate::code) struct Writer<S>(S);

impl Writer<Vec<u8>> {
    /// A writer of an entry.
    pub(in crate::code) const fn entry() -> Self {
        Self(Vec::new())
    }

    /// The bytes written.
    pub(in crate::code) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

impl<S: Sink> Writer<S> {
    pub(in crate::code) fn byte(&mut self, byte: u8) {
        self.0.put(&[byte]);
    }

    pub(in crate::code) fn number(&mut self, mut number: usize) {
        loop {
            let low = u8::try_from(number & 0x7f).unwrap_or(0);
            number >>= 7;
            if number == 0 {
                self.byte(low);
                return;
            }
            self.byte(low | 0x80);
        }
    }

    /// A text: its length and its bytes, which a read holds in a block.
    pub(in crate::code) fn text(&mut self, text: &str) {
        self.number(text.len());
        self.0.put(text.as_bytes());
        self.0.own(text.len());
    }

    /// An optional scope: 0 for none, else its id and one.
    fn scope(&mut self, scope: Option<ScopeId>) {
        self.number(scope.map_or(0, |id| id.at() + 1));
    }

    fn span(&mut self, span: Span, hash: SpanHash) {
        self.number(span.start);
        self.number(span.end - span.start);
        self.number(span.first_line);
        self.number(span.last_line - span.first_line);
        self.0.put(hash.as_bytes());
    }

    /// An index, in the order a read takes it: its scopes, definitions,
    /// module files, steps, imports, macro invocations, macro modules,
    /// local scopes, local bindings and first steps, its file's doc, then
    /// its manifest.
    fn index(&mut self, index: &FileIndex) {
        self.number(index.scopes.len());
        for scope in &index.scopes {
            self.scope_entry(scope.parent, &scope.name);
        }
        self.number(index.definitions.len());
        let mut previous: Option<Span> = None;
        for definition in &index.definitions {
            self.definition(definition, previous);
            previous = Some(definition.span);
        }
        self.number(index.rust.module_files.len());
        for module in &index.rust.module_files {
            self.module_file(module);
        }
        self.number(index.rust.steps.len());
        for step in &index.rust.steps {
            self.step(step);
        }
        self.number(index.rust.imports.len());
        for import in &index.rust.imports {
            self.import(import);
        }
        self.number(index.rust.invocations.len());
        for invocation in &index.rust.invocations {
            self.invocation(invocation);
        }
        self.binders(&index.rust);
        self.byte(doc_code(index.doc.as_ref()));
        self.doc(index.doc.as_ref());
        match &index.manifest {
            None => self.byte(0),
            Some(manifest) => {
                self.byte(1);
                self.manifest(manifest);
            }
        }
    }

    /// A manifest, in the block of its box: its package and its
    /// workspace, each a byte 0 when it has none.
    fn manifest(&mut self, manifest: &Manifest) {
        self.0.own(size_of::<Manifest>());
        match &manifest.package {
            None => self.byte(0),
            Some(package) => {
                self.byte(1);
                self.package(package);
            }
        }
        match &manifest.workspace {
            None => self.byte(0),
            Some(workspace) => {
                self.byte(1);
                self.number(workspace.dependencies.len());
                for dependency in &workspace.dependencies {
                    self.text(&dependency.name);
                    self.optional_text(dependency.path.as_deref());
                }
                self.number(workspace.exclude.len());
                for path in &workspace.exclude {
                    self.text(path);
                }
                self.byte(edition_code(workspace.edition));
            }
        }
    }

    fn package(&mut self, package: &Package) {
        self.optional_text(package.name.as_deref());
        self.optional_text(package.workspace.as_deref());
        self.byte(match package.edition {
            PackageEdition::Own(edition) => edition_code(edition),
            PackageEdition::Workspace => WORKSPACE_EDITION,
        });
        self.number(package.targets.len());
        for target in &package.targets {
            self.byte(target_kind_code(target.kind));
            self.optional_text(target.name.as_deref());
            self.optional_text(target.path.as_deref());
        }
        self.number(package.discovery.len());
        for (kind, on) in &package.discovery {
            self.byte(target_kind_code(*kind));
            self.byte(u8::from(*on));
        }
        self.number(package.dependencies.len());
        for dependency in &package.dependencies {
            self.byte(dependency_kind_code(dependency.kind));
            self.text(&dependency.name);
            self.number(dependency.line);
            match &dependency.source {
                DependencySource::Path(path) => {
                    self.byte(0);
                    self.text(path);
                }
                DependencySource::Workspace => self.byte(1),
            }
        }
    }

    /// An optional text: a byte 0 for none, else 1 and the text.
    fn optional_text(&mut self, text: Option<&str>) {
        match text {
            None => self.byte(0),
            Some(text) => {
                self.byte(1);
                self.text(text);
            }
        }
    }

    /// A scope, whose segments a read holds in a block of their own.
    fn scope_entry(&mut self, parent: Option<ScopeId>, name: &[Segment]) {
        self.scope(parent);
        self.number(name.len());
        self.0.own(name.len().saturating_mul(size_of::<Segment>()));
        for segment in name {
            self.segment(segment);
        }
    }

    /// A definition, its span written as one byte when it is `previous`.
    /// Its kind's byte holds its test mark in bits 5 and 6 above the
    /// kind's code; its marks hold its role in bit 0, its visibility in
    /// bits 1 to 3, its doc's code in bits 4 and 5 and its self type's in
    /// bits 6 and 7.
    fn definition(&mut self, definition: &Definition, previous: Option<Span>) {
        self.number(definition.scope.at());
        self.byte(kind_code(definition.kind) | test_mark_code(definition.test) << 5);
        let doc = definition.doc.as_ref();
        self.byte(
            role_code(definition.role)
                | visibility_code(definition.visibility) << 1
                | doc_code(doc) << 4
                | self_type_code(definition.self_type) << 6,
        );
        match previous == Some(definition.span) {
            true => self.byte(1),
            false => {
                self.byte(0);
                self.span(definition.span, definition.hash);
            }
        }
        self.doc(doc);
    }

    /// The text of `doc`, if there is one; its code is written apart.
    fn doc(&mut self, doc: Option<&Doc>) {
        if let Some(doc) = doc {
            self.text(doc.text());
        }
    }

    /// A module file: its scope, a byte of its role in bit 0 and its
    /// `#[macro_use]` in bit 1, then its paths, each a `cfg_attr` names
    /// with a byte of its file's role.
    fn module_file(&mut self, module: &ModuleFile) {
        self.number(module.scope.at());
        self.byte(role_code(module.role) | u8::from(module.macro_use) << 1);
        self.optional_text(module.path.as_deref());
        self.number(module.cfg_paths.len());
        for (path, role) in &module.cfg_paths {
            self.text(path);
            self.byte(role_code(*role));
        }
    }

    /// A step: a byte 0 and the scope of the module its path starts in,
    /// or 1 and the step it comes after; then its segment.
    fn step(&mut self, step: &PathStep) {
        match step.before {
            Before::Start(module) => {
                self.byte(0);
                self.scope(module);
            }
            Before::Step(at) => {
                self.byte(1);
                self.number(at);
            }
        }
        self.text(&step.segment);
    }

    /// An import: its last step and its line, a byte of its role in bit 0,
    /// its kind in bits 1 and 2, its lead in bits 3 and 4 and whether a
    /// macro is invoked by it in bit 5, then for a `use` leaf or an
    /// `extern crate` what it binds: a byte 0 for its last segment, 1 and
    /// the alias, 2 for nothing, or 3 for a glob.
    fn import(&mut self, import: &Import) {
        self.number(import.last);
        self.number(import.line);
        let (kind, binds) = match &import.kind {
            ImportKind::Code => (0, None),
            ImportKind::Use(binds) => (1, Some(binds)),
            ImportKind::Reexport(binds) => (2, Some(binds)),
            ImportKind::ExternCrate(binds) => (3, Some(binds)),
        };
        let lead = match import.lead {
            Lead::Crate => 0,
            Lead::Unresolvable => 1,
            Lead::Name => 2,
        };
        let invoked = u8::from(import.invoked);
        self.byte(role_code(import.role) | kind << 1 | lead << 3 | invoked << 5);
        match binds {
            None => {}
            Some(Binds::Last) => self.byte(0),
            Some(Binds::Alias(name)) => {
                self.byte(1);
                self.text(name);
            }
            Some(Binds::Nothing) => self.byte(2),
            Some(Binds::Glob) => self.byte(3),
        }
    }

    /// A macro invocation: its name, its line and a byte of its role.
    fn invocation(&mut self, invocation: &Invocation) {
        self.text(&invocation.name);
        self.number(invocation.line);
        self.byte(role_code(invocation.role));
    }

    /// What binds a path's first name past `rust`'s modules' items and
    /// `use`s: its macro modules, local scopes, local bindings and first
    /// steps, each none where it holds no [`Binders`].
    fn binders(&mut self, rust: &RustFacts) {
        self.number(rust.macro_modules().len());
        for module in rust.macro_modules() {
            self.scope(*module);
        }
        self.number(rust.local_scopes().len());
        for outer in rust.local_scopes() {
            self.outer(*outer);
        }
        self.number(rust.local_bindings().len());
        for binding in rust.local_bindings() {
            self.local_binding(binding);
        }
        self.number(rust.first_steps().len());
        for first in rust.first_steps() {
            self.first_step(*first);
        }
    }

    /// A local scope's outer one: 0 for its module, else 1 plus its place.
    fn outer(&mut self, outer: Option<usize>) {
        self.number(outer.map_or(0, |outer| outer.saturating_add(1)));
    }

    /// A local binding: its scope, then a byte 0 and the name of the
    /// file's own, 1, the name and the last step of a `use`, or 2 and the
    /// last step of a glob.
    fn local_binding(&mut self, binding: &LocalBinding) {
        self.number(binding.scope);
        match &binding.bound {
            LocalBound::Own(name) => {
                self.byte(0);
                self.text(name);
            }
            LocalBound::Use { name, last } => {
                self.byte(1);
                self.text(name);
                self.number(*last);
            }
            LocalBound::Glob { last } => {
                self.byte(2);
                self.number(*last);
            }
        }
    }

    /// A first step: its step, then 0 for the crates alone, else 1 plus
    /// the place of its local scope.
    fn first_step(&mut self, first: FirstStep) {
        self.number(first.step);
        match first.from {
            ReadFrom::Crates => self.number(0),
            ReadFrom::Local(scope) => self.number(scope.saturating_add(1)),
        }
    }

    fn segment(&mut self, segment: &Segment) {
        match segment {
            Segment::Name(name) => {
                self.byte(0);
                self.text(name);
            }
            Segment::Impl { name, arguments } => {
                self.byte(1);
                self.text(name);
                match arguments {
                    None => self.byte(0),
                    Some(arguments) => {
                        self.byte(1);
                        self.text(arguments);
                    }
                }
            }
        }
    }
}
