# Changelog

All notable changes to this project will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
This project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Fixed

- **A directory anchor agrees across checkouts.** It resolves only where the directory holds a file the walk reaches from it, of any kind, and git ignores neither the directory nor one above it: a directory left empty, or holding only what the walk passes over or git ignores, such as a `__pycache__/` a deleted module left, no longer resolves in the work tree while a fresh clone and the commit gate say it does not, and its finding says the directory holds no file the walk reaches. The commit gate and a review of a range judge a directory by what the index or the commit holds, never by the disk, a tracked symbolic link or submodule counting as no file there as on disk.
- **An anchor on a file git ignores.** `apply` warns of one (`ignored_anchors` in its collisions), judged by the walk's own ignore listing, as no clone holds the file, and of a directory anchor whose files git ignores, which resolves in no tree. `check` in another worktree calls a file anchor there pending while the worktree that made the file holds it, where it failed as stale, and the commit gate reads the file from the disk as `check` does, where it refused every commit as stale.
- **A directory git ignores.** The walk of the code tree runs `git ls-files` once for what git ignores and passes over it, so a `dist/` of bundled JavaScript or any other build output is no longer indexed, searched, counted by `map` or a candidate where an anchor resolves, in the work tree as on the commit gate's side, which never held it. A file an anchor names there is still read, and alone, from the disk by both. In no repository, or where git fails, which a warning says, the walk takes what it took before.
- **`review` under `shared`.** It lists the decisions a change touched when the graph's history holds no `accept`, as after a migration: the graph is read after its first commit, where every decision used to read as recorded by the change.
- **`review --origin`.** It lists every revision the origin's commits made under `shared`, an anchor edit or a proposal removed included, where it kept only those whose decision held the origin; under `tracked` a deleted file and a revision that rewrote no text name no origin, where they named the one an earlier text left.
- **An anchor whose symbol comes to name another definition.** It no longer does so in silence: `review` says what the symbol named and what it names now (`code_replaced`), whether the definition went or a new one of its whole path came, and `check` warns of an anchor that resolves through a path it only ends where git's history shows its file lost its whole path (`replaced`), with that path whole as a repair `repair_anchors` writes when listed.
- **The commit gate under `sh -e`.** The line `trurlic install --git-hook` gives for a hook of yours, and the hooks it writes, refuse a commit on the gate's status 1 alone in a hook run with `-e`: a `trurlic` missing from `PATH` or any other status lets the hook go on.
- **An acceptance no tool wrote.** A decision file set accepted by hand, an accepted choice rewritten in place, or a new file written accepted no longer passes in silence. Under `shared` the graph's history tells each hand edit from a tool's write and an `accept`: `check` fails on an accepted text a hand edit wrote, whatever a tool wrote over it or wherever a rename took it, the gate under `"block"` refuses it, and `accept` refuses until each is restored, so no `accept` seals one; each comes with the command that restores the file as it was before that edit. A tool's own write of an accepted text, as a repair of its proof, is none. Under `tracked` an `accept` and a hand edit write the same diff, so `review` and the gate list each acceptance a change holds, with its restore, and refuse none; a proof's test that a repair moved in an accepted text is no acceptance there either, as it moves like an anchor. `review --origin` lists every acceptance and deleted accepted file, as none records an origin; under `shared` an origin's commits hold no hand edit. Each restore quotes its paths for the shell.
- **The commit gate's `project.toml`.** A commit is judged by the stricter of `HEAD`'s `project.toml` and its own, so it no longer lowers its own bar: `[hooks] commit = "block"` on either side blocks, and a decision asks the owner first where either side's `[ownership] ask_first` lists its component, in `review` too; a commit that changes either table says so in a `project.toml:` line. Nor does the `placement` a commit or the disk states choose its judge: where the project's git holds `.trurlic/` at `HEAD` or in the commit, the commit is judged as under `tracked`, and one that takes `.trurlic/` out of git by the graph on disk held to `HEAD`'s `project.toml`, each said in a `project.toml:` line; `review` reads such a graph's changes from the project's diff, not from a history it does not have. A staged `project.toml` that does not read is refused under `"block"`, as a staged decision file is, and one on disk that does not read is refused where `HEAD`'s blocks; both used to let the commit through.
- **`review` agrees with git on a file taken out of the index and kept on disk.** It is no change where `git add` would stage `HEAD`'s mode and blob again, as git hashes it, so a file checked out under `core.autocrlf`, an `eol` attribute or a clean filter is no longer reported changed; a flipped execute bit is a change, and a link kept with its target is none.
- **A revision that keeps the accepted choice.** `review`, `status --section queue` and the form of `accept` name the fields a revision changes of the accepted text (`changed`), and show the accepted choice beside the proposed one only where the two differ, where they printed one choice twice.
- **`review --range` judged by today's decisions.** A range whose end holds no graph that reads, under `shared` or where its graph file does not read as the current format, says so (`decisions_today`, and a line). Under `tracked` it then lists no interdiff or accepted change computed against today's graph; under `shared` it lists both from the graph's own history, as a review of the work tree does, whatever the range.
- **A changed file the index holds none of.** `review` names each, of a kind no resolver reads or one the index refused, with its cause, after the files with uncovered code so a page cut short leaves it out first, and the hunks of any file its coverage leaves out say why (`left_out`): it counted such a file as lines outside every definition or as not code, and gave its hunks 0 uncovered lines.
- **A rename under `shared`.** `review` lists a decision renamed through `apply`, or moved by hand with its text kept, as revised from its old name, as under `tracked`, through every rename of the stretch, where an accepted one read as deleted, with a restore that brought back its old file beside the new one; an accepted decision renamed and then deleted is restored under its old name.
- **`migrate`'s backup.** It holds the graph files as the migration read them under the lock, and the report, built in `.trurlic/.state/backup/`, flushed and renamed into place whole: a FIFO in `.trurlic/` no longer holds `migrate` under the lock, and a run stopped during the copy no longer leaves a partial `.trurlic-backup-*`, as the next `migrate` removes what it left. A file in `.trurlic/` that is no graph file, which no migration changes, is no longer copied.
- **A symlink inside `.trurlic/`.** The store follows none: a node file or `project.toml` that is a symlink fails the load as a FIFO does, where it was parsed through the link and its parse error quoted the bytes of the file it led to, `/proc/self/environ` or a credentials file among them, in every tool result. `components/`, `decisions/`, `.state/` and its `tmp/` that are symlinks refuse every read and write, naming the directory, where a read made its lock file and a write its temp files in the directory the link led to. The index's cache, never authoritative, refuses nothing: as a symlink it is a miss, and its write a warning that names it, where its entries were read and written in the directory the link led to and that directory's files pruned. The journal and a cache entry are read with no symlink followed too. A `.trurlic` that is a symlink is still followed.
- **Two states no write leaves, and a read-only lock file.** Decisions whose waiting removals lead in a ring back to themselves, two or more, fail `check` on each edge of the ring (`removal_cycle`), as the owner could confirm none of them, and so does a proposed revision whose text is the `accepted_text` it keeps (`unchanged_revision`); both passed. A repair of a test that brings a revision back to its accepted text accepts it again, as a revise back to it does, where it left it proposed. A read takes its shared lock on a `.state/lock` it may only read, in a `.state/` it may not write, where it refused every read.
- **`init` leaves a whole graph or none, and one graph a tree.** Each `init` lays the graph out in a directory of its own beside its place, `.trurlic.init.<pid>-<n>`, its shared repository included, flushed and renamed to `.trurlic/` last, so a killed `init` leaves no half-made `.trurlic/` that every command and the next `init` refuse. A killed one leaves its own directory, which no command reads and the next `init` succeeds beside; remove it by hand. A shared `init` in a work tree writes its `info/exclude` line before the graph, so a stopped one leaves no graph that `git add -A` commits as an embedded repository, and a tracked `init` refused under an ignore rule names the rule's file, line and pattern. `init` refuses below a graph, or in a linked worktree a shared main graph serves, naming that graph, where `--placement tracked` nested a second graph in silence. A tracked graph keeps `.state/` out of git with `.trurlic/.gitignore`, where `init` appended `.trurlic/.state/` to the project's `.gitignore`: a clone without that line committed the lock with `git add .trurlic`, and a `.gitignore` that is a symlink, which git does not read, was appended through. A tracked graph whose project's `.gitignore` holds the line needs nothing.
- **A hand edit made while a write runs.** A write no longer overwrites or deletes in silence a graph file a hand changed, made or deleted after the write read the graph: the write is refused with nothing written (`changed_since_load`), and the same call again builds on the file as it is now.
- **A graph directory that takes no rename.** A write into a directory that refuses a rename or a removal, as one made read-only, is refused with nothing written, where its journal was left behind and every later read failed on it.
- **A journal or a lock file of any size.** The commit journal is held to 32 MiB: a write whose journal would pass it is refused with nothing written, and a larger `.state/txn.toml`, as a sparse file, is refused unread with the step that clears it, where every read held it whole in memory. A waiter that names the lock's holder reads 32 bytes of `.state/lock`, where it read the file whole.
- **A replay of a stopped write onto other files.** The journal of a stopped write records what the write read at each file it names, and the next command finishes the write only on those bytes: a staged file a cleanup took (`git clean -X` under `tracked`) no longer lets a rename's removal delete its only copy, and a journal left waiting is no longer replayed onto another branch's checkout. Either is refused with nothing done, and the message names the file to bring back, as on the branch the write was made on, to finish the write, and says that deleting `.state/txn.toml` drops the write and leaves every file as it is. A journal an earlier trurlic left records none of those bytes, and is refused where it removes or replaces a file.
- **A kill inside a shared graph's history commit.** It no longer leaves `HEAD.lock` and the branch's lock in `.trurlic/.git` to refuse every write on git's message while `check` passes. The commit is built on `.trurlic/.state/index` before the write's commit point, so after it only the move of `HEAD` takes a lock in `.git`. A leftover `index.lock`, `HEAD.lock` or branch lock refuses a write before it writes anything, `check` fails on each and on a history commit that waits, naming the fix, and a lock a stopped trurlic left on its own index goes at the next write. A stopped write whose commit can no longer land, its `HEAD` moved or its repository gone, is dropped with a warning, and its files wait for the next write's commit. A journal an earlier trurlic left under `shared` holds its history step in another form, and is refused with the step that clears it.
- **A revision that replaces a proof whose test is gone.** `accept` judges the anchors and the test that the revision's own text names, and no longer refuses it as `unresolved` for the test of the accepted proof it replaces or drops: the owner can accept it on every surface, after which `check` passes. Until then `check` still fails on the accepted proof's missing test.
- **A macro invoked by its name alone.** A rule judges `name!()`, which rustc finds through `#[macro_use]` or the order of a crate's definitions, as a name of the one other file of its crate whose `macro_rules!` defines it, and `map` draws that edge; where several files of the crate define the name, it names one of them, as a path to `cfg` twins does (below). It read no such name, so a rule that forbade the file holding the macro held. A file's own macro hides only the invocations its textual scope reaches, read exactly within the file. Where a crate declares a `#[macro_use]` module whose file the walk skips or the index refuses, each such name in the crate is unknown. A path that invokes a macro, `crate::name!()` or `crate::m::name!()`, ends at a macro, never at a module, type or function of the name: at a crate's root the file whose `#[macro_export]` macro has the name, or one of those that export it, else where a `use` of the name leads, where it named the crate's root file or the module of the name. A macro of `std` or of a dependency names nothing.
- **A missing anchor of a decision never accepted.** `check` calls it `unresolved`, still a note, where it called it `planned`, code not written yet, even when the code had been deleted: where nothing is at its path it names the commit that git's history shows removed the file there, a deletion or a move, or a change not committed that did, read from the path-limited log alone; a symbol its file no longer defines says its cause alone. `status --section anchors`, a frame and `status --section decision` call it `unresolved` too, whatever the status, and `map --decisions` and `status --section decision` count it in `anchors_not_resolving`, where both counted the anchors of decisions ever accepted alone; the page draws such a decision as not resolving. `accept` refuses one as `unresolved`, where its refusal was `planned`, and its form says that an anchor or the proof's test does not resolve in this tree and that the decision is accepted once it resolves, where it said its code was not written yet. The word `planned` is gone from both.
- **A crate's targets as its manifest states them.** The code index roots a crate's `mod` walk at each target its `Cargo.toml` states, `[lib]`, `[[bin]]`, `[[test]]`, `[[bench]]`, `[[example]]` and `package.build`, at its `path`, and at what cargo's discovery finds for each kind that `autolib`, `autobins`, `autotests`, `autobenches`, `autoexamples` or `build = false` leaves on. It rooted the walk at cargo's default places alone: a library at a `[lib] path` was unreached, its imports unresolved and a rule over it undecided, and under `autotests = false` each file beside a test's root read as a target of its own. A virtual workspace's root roots no target, where a stray `src/lib.rs` beside it was walked, and a `mod` a `#[cfg_attr(.., path = "..")]` declares reaches each file it may name as `cfg` twins, where that file was unreached. A `#[path]` is read in every form of a string literal, raw or with escapes, where only a plain one was. A twin only a test builds, one a `cfg_attr` names under `test` or the module's own file where a `cfg_attr` names another under `not(test)`, is test code, and a path in code names the other twin, where it named one of the two.
- **A rule left undecided says where.** `check`, `status --section rules`, `review` and the page list each name a rule cannot judge at its judged node, file and line, with the name as the file spells it and its cause, and a file whose names are all unknown by its path, where they counted the names by cause and named no file. `status` lists the first ten of each of a rule's lists, its offending names, its unresolved entries and its undecided names, and counts the rest of each in a field of its own (`offences_omitted`, `unresolved_entries_omitted`, `undecided_omitted`), where one `omitted` counted offences and unknown entries together; the page's decision view lists the undecided names with their count. A name that names one of several files the tool cannot choose between, a path to a module that `cfg` twins hold or to a name several of them hold, or a macro several files of the crate define or export, breaks a rule that allows none of those files, at its line, once for each file, where it left the rule undecided; it stays undecided where the rule allows some of them alone.
- **A path through a facade over another workspace crate.** `map` draws the edge of `crate::facade::name`, where `facade` re-exports `name` from another crate (`pub(crate) use other::name`, a list, an alias or a module of it with the path going on into it), to the facade's file, or to the last facade of a chain, where it counted the import unresolved. A name a glob of another crate brings stays unresolved, as one an in-crate glob brings does. A file's frame (`map --frame`) lists each import of its file that resolves to no file, with its line and path as spelled, so a level's `imports.unresolved` count can be read import by import.
- **A level of `map` costs its tree and its page.** A page builds the record of each child it reaches, from its first to the first it leaves out, and no other, where every child's record was built on each call before the page was cut: on a level of files whose modules chain deep, each a `#[path]` below the last, one page built every module path whole, in time and memory that grew with the square of the chain's depth.
- **A crate of edition 2015.** A `Cargo.toml` with no `edition`, or one that takes `[workspace.package] edition = "2015"`, has its `use` paths and its paths led by `::` read from the crate's root module, as rustc reads them: `use b::f;` in any module, a module inside a function too, names the file of `crate::b`, in a rule and as an edge, where it was read as edition 2018 does, named nothing and let a rule that forbids it hold. A root item wins over a dependency of its name, a root `extern crate` names its crate, and a glob or a re-export so led is followed as one led by `crate`. Where a crate's manifest is unread, its `edition` is no string, or it takes its workspace's edition and no read workspace root states one, such a path leaves a rule undecided as of an unknown crate. Target discovery follows the edition: in edition 2015 a kind of target the manifest states one of is not discovered unless its `auto*` key says `true`.
- **`install.sh` where `gh` is logged out.** It skips the build provenance check with a warning and installs, as it does where `gh` is missing, where it refused to install. A checksum mismatch prints each part of its message on a line of its own, where it printed `\n`, and the next steps name `git add .trurlic` for a tracked graph.
- **An anchor finding names the spelling that fixes it.** An anchor that writes a trait as a plain segment, `Display::fmt`, is still stale or unresolved, and its cause now names the paths it names as `Type::<Trait>::member`; an ambiguous anchor names the paths its symbol names; an unverified one on a file no resolver reads, a `.cu` file, names the anchors on headers of the tree that declare its whole path. Each list names five and counts the rest, and none is a repair `repair_anchors` writes.
- **What `map` does not read.** A file the walk reaches and does not take, of a kind no resolver reads such as a `.cu` kernel, or data or prose no anchor names, is a node of its directory, counted in its `lines.unread_files`, found by a search of its path and framed as `not_read` with why, where a directory of kernels counted its one header's lines as all of it and a search or a frame found no kernel. Only `map` lists such a file, so `check`, `status`, `review` and the commit gate read a tree of assets at the cost they read it before, and the page's change stamp folds such a file's path alone, so one that comes or goes moves it and a write to one does not. The stamp folds the length and modification time of each file an anchor names, wherever it lies, so a write to an anchored data or prose file, or to one outside the walk, moves it, where the page kept a frame, a verdict and a text that file no longer held. A child's `imports` holds `unresolved`, the Rust imports that resolve to no file, where the child held `unresolved_imports`, and `unread_files`, the files whose imports the index does not read: of Python, TypeScript, JavaScript, C or C++, and a Rust file or a `Cargo.toml` with no index, the files whose names leave a rule undecided. Such a file's frame lists no unresolved import, where both read as none unresolved. A file of a kind no resolver reads, a `.cu` kernel among them, is not read and not judged: no rule judges a name in it, and it counts in `lines.unread_files` and, as data and prose, never in `imports.unread_files`. The page's readout of a node says how many of its files are not read and how many have imports not read, and says the node uses nothing only where neither is any, where it said a directory of kernels or images uses nothing. A rule's entry that holds no file the walk takes is an unresolved entry, one name in every surface: `unresolved_entry` as a result and a finding's kind, `unresolved_entries` and `unresolved_entries_omitted` in `status`, `unresolved_entry_errors` in `check`'s counts and "unresolved entry" on the page, where they were `unknown_node`, `unknown_nodes`, `unknown_node_errors` and "unknown node", and `check` and `status` say it holds no file the walk takes, where they said it was no node of the code tree, of a node `map` lists. `place` is a Rust file's alone: `no_module` is gone.
- **`map` on a file an anchor brings.** A data or prose file an anchor names outside the walk, a TOML file under a hidden directory or one git ignores, has its frame with its lines, definitions and the ranges its anchors cover, and a search finds its definitions, a TOML or JSON file's keys among them, as of a file the walk reads, where its frame said `not_walked` with no line or definition and no search found the key the anchor resolves to; `not_walked` is gone.
- **`brief` of a path it misread.** It no longer answers no decision in silence: `file::symbol`, as every command prints an anchor, is a brief of its file, where it matched nothing below the directories above it; a page names by position each path that names nothing under the code root, a file not yet written, a misspelt one, one in the wrong case or one through a symlink, which the walk does not follow (`missing`); it counts the decisions anchored below each path, which `trurlic map --json --decisions <path>` lists (`below`), where a directory with hundreds below answered none; and a brief of files that lists none counts the project-wide decisions, which `--component project` lists (`project_wide`). `.` is a brief of a directory, counting every decision below it, where the tool refused it as empty: the code root given to the tool, the working directory on the command line.
- **A path given on the command line.** `brief`, `review` (its paths and `--path`) and `map` (its node and `--frame`) read a path from the working directory, as git does, where a call from a subdirectory looked for it at the code root, and take an absolute path under the code root, where `brief` and `review` refused it. The tools read an absolute path under the code root as the path below it, and refuse one outside naming the root; a relative path given to a tool is read from the code root as the command line reads one, so `./`, `./.` and `.` name the code root, `./x`, `x/` and `x//y` name `x` and a `..` inside the root takes the segment before it, where a tool refused `./` as empty and `./.` and `x/./y` for their `.` segment, and `map` refused `./x/`, which the command line read as `x`. A path not in UTF-8 is refused naming it, and an empty path is refused as empty by a tool and its command alike, `.` naming the code root. `map --from` is still an address as a page gives it. `review`'s `path`, the file whose hunks `section: "hunks"` gives, is held to no anchor's grammar, so a changed file whose name holds a character no anchor may hold, a bidirectional control among them, has its hunks, where the call was refused and the page's file head showed `invalid_argument`.
- **The command line speaks in flags.** A refusal of `brief`, `review`, `status`, `map`, `check --decision` and `accept` spells each argument it names as the command takes it, `--from-position`, `--section decision`, `<NODE>` or the path as given, where it named the tool's JSON argument, `from_position`, `section: "decision"` or `files[0]`; under `--json` the refusal's JSON stays the tool's. `brief`, `map` and `check --decision` print their JSON with `--json` or without it, where `--json` was required. `trurlic accept` with neither names nor `--origin` names both, where it hid `--origin`. Names under which nothing waits for the owner are refused, as an origin under which nothing waits is, so `trurlic accept` exits 1 on a miss either way, where names exited 0. `review --range a..b..c` is refused as no range, where it named `base`, and arguments of `accept` that hold neither selector are refused naming no field, where they named the field `""`.
- **Pages and counts.** A page of `status --section lint` keeps room for a `next` as long as the longest name the patterns read, so a graph whose hand-named files pass the write's limit on a name no longer has a page cut past the budget and findings that fall on no page. A text cut to fit a page of any command loses what JSON escapes it in, by the bytes of the escapes, where a text of escapes was cut to nothing. `trurlic status` prints the project-wide decisions on a line of their own, `project-wide:`, where `by component:` listed them as one component more than `components:` counted, and prints `by component:` only over a component it lists. `--from` naming no decision of the queue says so, where it said the graph had changed.
- **The queue in the order Review draws it.** `status --section queue` gathers what waits after the decisions that ask first, the revisions and the removals by origin, each origin at the rank of its first decision, and ranks a removal that asks first among the removals; the page groups runs of one origin as given, so `j` and `k` step through the queue as Review draws it, where the page regrouped it by origin. `status` counts `waiting`, every item of the queue, which the Review tab and the band show where they showed the proposed decisions alone, without a waiting removal. Each item of the queue names its `group`, the first rule of the order (`asks_first`, `revision`, `removal`, `proposal`), and `groups`, in the queue's counts of `status` and of `review`, counts the items of each group under its name, so the four add up to `waiting`: a revision that asks first counts under `asks_first` alone and a removal that asks first under `removal` alone, where `asks_first`, `revised` and `removals` each counted every item its flag marked, the rest went uncounted and a chip of the band showed more than the rows of its section. The text of `status --section queue` heads each row with its group, a removal that asks first and a revision that asks first saying so beside it, and `status` and `review` count the queue by group, where rows were labelled by their flags and the counts added up to no total. A chip of the band jumps to its section.
- **The map on a resize.** The page lays the map's tiles out again when a resize changes its width, where they kept the width they were drawn at.
- **A search hit's schema.** The schema of `map --search --json` and of the page's search route states that a hit holds exactly one of `address` and `definition`.

### Changed

- **Likely duplicates show where they can be acted on.** `status --section decision` and the decision on the page no longer list a decision's likely duplicates (the `duplicates` field and the `likely duplicate` lines are gone): a cosine of the words two decisions share also pairs sibling decisions written from one template, which no threshold tells from a restatement. `status --section lint` lists the pairs on request, and `apply` lists the likely duplicates of each decision a batch wrote, while the batch can still be revised.

## [0.4.0] — 2026-12-04

0.4.0 replaces the 0.3 surface: a new file format, five MCP tools, a code index, and checks that need no model. `trurlic migrate` carries an existing graph over. Each command's `--help` and each tool's schema hold the detail.

### Added

- **Five MCP tools, each with a CLI twin.**
  - `brief`: the decisions on up to 100 paths, or of one component, paged.
  - `apply`: the one write. A batch of up to 50 ops is committed once or refused whole, naming the op and the rule. `expects` refuses a write over a decision another session changed, and the result lists the batch's collisions: accepted decisions revised, shared anchors, likely duplicates.
  - `accept`: the one way a decision becomes accepted. The owner answers in the client's form (MCP elicitation), with `trurlic accept` on a terminal, or on the page. A removal or merge of an accepted decision waits for the owner too.
  - `status`: counts and validation issues; on request the anchor findings, the queue of proposed decisions, quality findings and likely duplicates, what each rule finds, or one decision whole.
  - `review`: what a change did to the decisions: those whose code it touched, the rules it breaks, the anchors it leaves unresolved, the changed definitions no decision covers. By default the work tree against where its branch forked; `--staged`, `--base`, `--range`.
- **A code index.** An anchor resolves to a file, a directory or one definition, in Rust, Python, TypeScript, JavaScript, C and C++, and in TOML, JSON, Makefile and Markdown files. `check` and `status` report anchors that are stale, ambiguous or malformed. A definition is tracked by a hash of its tokens, which a formatter's layout does not move.
- **Anchor repairs.** `check` shows where git's history says a stale anchor's code went, and `apply` writes it with `repair_anchors`.
- **A decision's proof.** `proof = {rule = {nodes, names_only, ordered}}` states which part of the code may name which; `check` judges it over the paths Rust code writes and the dependencies a `Cargo.toml` states. `proof = {test = {file, symbol}}` names the test that holds a decision; `check` verifies it names a test and never runs it.
- **A quality bar at the write.** `[quality]` in `project.toml` sets limits and patterns (`refuse` or `warn`) that `apply` holds each decision to; `status --section lint` reports stored decisions that break it. [`examples/quality.toml`](examples/quality.toml) is a complete table.
- **Decisions that ask the owner first.** `[ownership] ask_first` names the components whose decisions an agent must not build on before the owner answers; by default the project-wide ones.
- **`trurlic install`.** `claude-code` registers the MCP server and writes the skills `trurlic-protocol` and `trurlic-design`; `--project` writes the protocol into the project's instruction file; `--remove` undoes each.
- **The commit gate.** `trurlic install --git-hook` writes `pre-commit` and `pre-merge-commit` hooks that judge what a commit stages. `[hooks] commit = "report"` (the default) prints and passes; `"block"` refuses a commit `check` would fail or one that touches a decision waiting for the owner.
- **`trurlic map --json`.** The code tree a level at a time, with the decisions and edges on each node; `--decisions`, `--frame <file>`, `--search <text>`.
- **`trurlic ui`.** The owner's page on 127.0.0.1: the queue of proposed decisions, each decision whole, the code tree, a file with its decisions beside its lines, and the change `review` reports. The owner answers on it. Only the address the command prints, which carries a token, opens it.
- **`trurlic check --json`**, the whole verdict as JSON, and **`trurlic fmt`**, which rewrites non-canonical files.
- **Graph discovery from every tree**: upward from the calling directory, through a `.trurlic` symlink, and from a linked worktree to the main worktree's shared graph.

### Changed

- **Store format 0.6.** `.trurlic/` holds node files only: `project.toml`, `components/<name>.toml` and `decisions/<name>.toml`, the file stem being the node's name. `trurlic migrate` walks one step per format from 0.1.0, in one journaled commit, and writes a backup with a report of what it drops: `connects_to`, decision `tags` and the project's `description`.
- **Strict loads, one canonical form.** An unknown key, a file over 1 MiB or a malformed anchor fails the load, naming the file. A fault that breaks no file (a dangling edge, a shared name, bad text) loads, and `check` reports it. Files are written in one canonical form, sorted and one element a line, so branches merge.
- **Text rules on every surface, hand edits included**: no control, bidirectional or zero-width characters, no tool-call markup, and a size limit per field.
- **`trurlic init` requires `--placement tracked|shared`.** `tracked` commits `.trurlic/` with the project. `shared` keeps it out of the project's git and gives it a repository of its own, `.trurlic/.git`, one commit per write. `check` judges the placement against git.
- **The MCP server holds no state.** `trurlic serve` starts without a store and loads the graph from disk on each call. It negotiates the protocol version (`2025-11-25`, `2025-06-18`); every tool declares an `outputSchema` and returns `structuredContent`; a refusal is an `isError` result `{"error": {"kind", ...}}`; an unknown tool is JSON-RPC `-32602`.
- **`trurlic status`** is the CLI twin of the `status` tool, with `--section` and `--json`.
- **`cargo install` builds from the repository**, `cargo install --locked --git https://github.com/trurlic-labs/trurlic`: the code index stands on a patched tree-sitter runtime vendored there, which crates.io cannot hold.

### Removed

- **The 0.3 MCP tools**: `record_decision`, `update_decision`, `remove_decision`, `record_pattern`, `remove_pattern`, `add_component`, `add_connection`, `check_pattern`, `get_decision_history`, `get_architecture`, `verify_against_decisions`, `get_context` and `get_decisions_for_file`. Writes go through `apply`, reads through `brief`.
- **`trurlic add`, `rename`, `remove`, `decide`, `gc` and `query`**: use `trurlic apply` and `trurlic brief --json`.
- **The workflow engine**: `advance`, `get_step_prompt`, steps, modes, concern tracking. No replacement.
- **Patterns** as a node kind.
- **The 0.3 `trurlic map`**: its server, frontend and npm build, and with them `tokio`, `axum`, `tower-http`, `rust-embed`, `opener` and `rand`.
- **`trurlic install --ide`, `--binary-path` and `--dry-run`**, every target but Claude Code, and `serde_yaml_ng`.
- **The MCP server's file watcher**, and `notify`.
- **`chrono`** (RUSTSEC-2026-0543), replaced by a std-only timestamp type that writes the same bytes.
- **Release binaries for macOS and Windows.** Releases are built for Linux x86_64 and aarch64 and run on glibc 2.35 or newer; `install.sh` refuses any other system. Elsewhere, build from source with `cargo install`.

### Fixed

- A panic no longer ends the MCP session: the request is answered `-32603`. A panicking CLI command exits 101.
- Every malformed JSON-RPC line is answered once; a line over 10 MiB is discarded whole.
- A read never sees half of a commit: reads take the shared lock and finish an interrupted write first. A finished write's journal cannot reappear after a power loss.
- Waiters take the graph's lock first come, first served, so under many sessions a write is no longer refused on the lock's timeout while another session takes the lock back.
- No read of the graph or the code tree waits on a FIFO, and `.state/lock` as a symlink is refused, where a write used to truncate the file it led to.
- A format version that does not parse is refused instead of read as an older one.
- I/O and TOML errors name their file; a closed output pipe exits 1 instead of aborting.

## [0.3.2] — 2026-10-03

### Fixed

- **A second writer on Windows waits for the lock.** File locking went through `fs2`, and a writer retried only on `ErrorKind::WouldBlock`. On Windows `fs2` reports a held lock as the raw `ERROR_LOCK_VIOLATION`, which std does not map to that kind, so a second writer failed at once with an I/O error instead of waiting. Locking now uses std's `File::try_lock` and `File::try_lock_shared`, which report a held lock the same way on every platform; the 5 s timeout stays. `fs2` and `winapi` are dropped.
- **Concurrent writers no longer lose each other's writes.** MCP and the map validated a write against the state they last loaded, before taking the file lock, and then committed the whole graph index from it, so a commit another process made in between was silently dropped (an edge, a node, a revision), and two processes could give two decisions the same file stem. Every write now takes the file lock, reloads the graph from disk and validates against that. A commit counter in `.trurlic/.state/generation` is raised by every commit, and a commit built on a state older than the store is refused. The map now takes its state lock before the file lock, like every other writer, and waits for a busy lock instead of answering 503 at once.
- **Watchers serve what is on disk.** The MCP and map watchers reloaded without a lock, so they could read a commit halfway through; dropped the events of a write that landed during a reload, so they kept serving removed nodes; and swapped a load in even when it predated the server's own last write. They now reload under a shared file lock, keep every event, check the format version, log failures with the store's path, and skip a load only when the server's own write overtook it, so deleting `.trurlic/.state/` does not freeze them. The map diffs and swaps under one lock, so its WebSocket events arrive in commit order.
- **A commit lands whole, or not at all.** A commit renamed its files one by one with `graph.toml` last, and nothing recorded it as a whole: a rename that failed midway left the earlier ones on disk, and an abort after `graph.toml` during `remove decision` left the decision file behind, so `status` counted the removed decision while `check` passed. Each commit now writes a journal, `.trurlic/.state/txn.toml`, naming every staged file before it renames anything. Once the journal is in place the commit lands: the next write, a command that finds the lock free, or a server's watcher applies it if the writer stopped. A write that fails after that point reports the commit as recorded but not applied (`CommitPending`).
- **Commits survive a power loss.** Nothing was flushed to disk, so a power loss could keep a rename and lose the data it pointed at, leaving an empty node file. Staged files, the journal and the directories they change are now flushed. Measured on WSL2 ext4, where one flush takes about 5 ms, an MCP `add_component` went from 3.5 ms to 40 ms median.
- **Commands no longer delete another process's commit.** Every command removed `.trurlic/.state/tmp/` on start without the lock, so a `status`, `check`, `serve` or `map` started during a commit deleted its staged files and the commit failed. Temp files are now removed only under the exclusive lock, and a command skips that cleanup while another process holds it. Staged files are named per process.
- **`check` reports a dependency cycle once, by its members, the same way on every run.** The cycle check named the decision its search started from, which hash order chose, and after finding one cycle it reported a second, false one at any decision that depended into the first, so the error count changed between runs of the same graph. It now finds each cycle as a strongly connected component and names its members, sorted; a decision that only depends into a cycle is not reported. Every validation issue is sorted, so `check` prints the same bytes on every run. The search keeps its stack on the heap, so a long dependency chain no longer overflows the stack.
- **An invalid graph no longer blocks every write.** A write was refused while the graph had any error, so one cycle left by a hand edit froze the store, and `gc`, which tolerated errors that were already there by comparing their messages, failed on a store with a cycle in about one run of six. Every write, `gc` included, is now refused only for an error it adds, matched on the error's kind and subject.
- **Every tool result fits 24 KiB.** On a seeded graph of 600 decisions, 1033 of 2305 tool calls returned more than 24 KB, up to 1.07 MB, so Claude Code warned or moved the result to a file the agent read in part. Every result, errors and writes included, now holds at most 24 KiB. A payload that fits is sent as before. A larger one keeps its shape: each list and string shrinks to a common level, short lists stay whole, the longest lose their tails, and a `truncated` array at the root names each cut by JSON pointer with the items or bytes it omitted. An error message is cut at a character and says how many bytes it lost.
- **Step prompts fit the budget and keep their instructions.** A step prompt lists the decisions the step works on, and on a component of 200 decisions it reached 330 KB. Its listings now shrink to fit, each ending with a line counting what it left out, while the step's instructions and the protocol stay whole. A step that walks the component's decisions no longer lists them a second time under EXISTING DECISIONS, and `cover_concerns` lists each area's covering decisions one per line.
- **Every server answers a read with the same bytes.** `get_context`, and `get_step_prompt`, which appends it, listed the decisions of connected components in an order each process seeded afresh; `record_decision` listed the components of a suggested pattern the same way, and the map sent the events of one change in hash order. All three now come in name order, so two servers on one graph answer a call identically and every map client sees one sequence of events.
- **`graph.toml` changes only with the graph.** Its `rebuilt` timestamp was rewritten by every commit, which changed the file on every write and conflicted across branches. The stamp is now kept as it was; files without it are read too. After a write, the in-memory index is the sorted one on disk.

### Added

- **Pattern removal: `remove_pattern` MCP tool and `trurlic remove pattern`.** A pattern could be recorded but never removed, and the cascade refuses to shrink a pattern below two members, so a pattern's last members could not be removed either. Both paths call one `Store::remove_pattern`, which deletes the pattern file with its `member_of` and `applies_to` edges in a single validated commit; member decisions are kept. An unknown name is a `PatternNotFound` error.

### Changed

- **MSRV is 1.90.** std's file locks are stable since 1.89 and tree-sitter 0.27 needs 1.90. A CI job now checks every target and feature with 1.90, so code that needs a newer compiler than `rust-version` claims fails the build.
- **`get_step_prompt` no longer returns `context`.** It appended the full `get_context` output to every step, although the prompt already carries the decisions the step works on; on the same seeded graph that copy made 960 of 1025 step prompts overflow. Call `get_context` for the brief.

### Removed

- **`trurlic check --rebuild`.** It deleted `graph.toml` before loading, so a load that failed left the store with no index, and it then committed without validating and dropped every edge but `belongs_to`. Every load already rebuilds the node list, hashes and `belongs_to` edges of a missing `graph.toml` from the node files, and the next write stores it; the other edges live only in `graph.toml`, so a damaged one is restored from version control.

## [0.3.1] — 2026-07-10

### Added

- **`verify_against_decisions` MCP tool.** Closes the implementation feedback loop: after an agent writes code, this read-only tool returns the architectural decisions that apply to the changed files, plus instructions to check the code respects them before committing. Given a `component` and a `changed_files` array, it partitions the component's decisions into affected and unaffected — a decision with `code_refs` is affected when any ref matches a changed file (bidirectional exact-or-directory-prefix match, so a directory-valued ref like `src/auth` matches a changed `src/auth/token.rs` and vice versa); a decision without `code_refs` is affected when it carries a `scope` or `boundary` tag and then applies to every changed file. Each affected decision reports the `affected_files` that triggered it. Project-wide rules are always returned in full. No file contents are read, no LLM is called, nothing is mutated — the same read path as `get_context`. Changed-file paths are normalized and validated (leading `./` stripped; backslashes, `..` traversal, and absolute paths rejected); a missing/empty `changed_files`, a nonexistent component, or an invalid path is a tool error, never a silent skip.

### Removed

- **`trurlic design` and `trurlic bootstrap` subcommands.** The CLI is no longer a design interface — Socratic design conversations, decision recording, and the advance loop now happen exclusively through MCP. The LLM subsystem that existed solely to serve those commands is gone: the `session/` module (design driver, bootstrap driver, LLM response extraction, session persistence), the `provider/` module (Anthropic/OpenAI/OpenRouter/Gemini/Ollama/Custom clients and SSE streaming), and the `config/` module (provider resolution, API-key handling). The `Error::ProviderConfig` and `Error::Api` variants are removed with them. The now-orphaned `reqwest` (HTTP client) and `zeroize` (API-key zeroing) dependencies are dropped from the manifest. The map, query tools, and component/decision management CLI are unchanged.
- **`.trurlic/.state/sessions/` directory.** `trurlic init` no longer creates this directory — it only ever held the design-session persistence and lock files written by the removed `session/` module. The `.state/tmp/` directory (used by atomic writes) is still created.

## [0.3.0] — 2026-07-05

### Added

- **`trurlic decide --ref` flag.** Code references can now be attached from the CLI via repeatable `--ref <file[::symbol]>` flags. The argument is split on the first `::` only — the file part is everything before it, the symbol part everything after. Validation flows through the existing `store::validate_code_refs` at the store trust boundary.
- **`get_decisions_for_file` query tool.** New read-only MCP tool and CLI command (`trurlic query file <path>`) that finds all decisions whose `code_refs` reference a given file (exact match) or any file under a directory (prefix match). Normalizes input paths (strips `./`, collapses `//`, rejects absolute paths and traversals). Results sorted deterministically by (component, name).
- **Agent / interactive mode separation.** `advance()` and `get_step_prompt` accept a `mode` parameter (`agent` | `interactive`). When omitted, `advance` returns `requires_mode: true` so the caller can present the choice. Agent mode removes comprehension gates (`SummaryGate`, `UserExplains`), skips step evidence validation, sets `requires_user_input: false` on every step, and uses autonomous prompt variants that instruct the AI to read source code and record decisions with `attribution="agent"`. Interactive mode preserves the existing Socratic design flow unchanged. Mode × task-type validation enforces that `learn` requires interactive (it builds user understanding) and `bootstrap` requires agent (it's autonomous extraction).
- **Agent protocol.** `AGENT_PROTOCOL` block replaces `INTERACTION_PROTOCOL` in agent mode — instructs the AI to analyze source code as primary evidence, record with `attribution="agent"`, flag domain-knowledge gaps with `[needs-review]`, and never wait for user input.
- **Mode-aware step prompts.** Every substantive step (`define_scope`, `analyze_code`, `cover_concerns`, `walk_decisions`, `verify_constraints`, `impact_check`, `pattern_detection`, `drift_check`, `coverage_audit`) now generates mode-specific instructions. Agent variants emphasize code reading and autonomous recording; interactive variants preserve the existing ask-then-record dialogue.
- **Code references on decisions.** Decisions carry an optional `code_refs` list — `{ file, symbol? }` entries pinpointing where a decision manifests in source (no line numbers, which go stale). Plumbed through `record_decision`, `update_decision` (revise replaces the refs), the map revise endpoint, and every context brief and step prompt. Paths are validated syntactically at the store trust boundary (relative, no `..` segment, forward slashes, no control characters) with counts capped by `MAX_CODE_REFS`; agent-mode prompts now instruct the AI to attach refs to every decision. Non-array or empty-symbol input is rejected, never silently dropped.
- **In-place decision revision with history.** A decision is a single document that evolves in place: `update_decision(mode="revise")` edits `choice`, `reason`, `tags`, or `code_refs` and, when a substantive field (`choice` or `reason`) changes, pushes the pre-edit values to a `history` list on the same node. History is chronological (oldest first) and ring-buffered to `MAX_HISTORY_ENTRIES` (20); the oldest entry drops when the limit is exceeded. The decision keeps its name and every incident edge across revisions.
- **Decision promotion.** `update_decision(mode="promote")` flips a decision's attribution from `agent` to `user`, marking it human-reviewed. Rejects a decision that is already `user`. Leaves history untouched.
- **`get_decision_history` MCP tool.** Returns a decision's current `choice`, `reason`, `attribution`, and `created`, its full chronological `history`, and a `revision_count`.
- **Decision health in `get_context`.** The full context brief carries a `health` object (`total`, `agent_unreviewed`, `stale`, `warning`). The warning fires on the first matching condition: more than 20 decisions (consolidate), more than 5 unreviewed agent decisions (pending review), or any stale decision (references deleted files). Unreviewed agent decisions carry a promote/revise call-to-action in the brief.
- **Staleness detection.** A decision whose `code_refs` all point to files missing on disk is flagged `⚠ STALE` in the brief and counted in `health.stale`. Decisions with no refs, or with at least one live ref, are never stale.
- **Coverage feedback on removal.** `remove_decision` reports a `coverage_impact` object naming concern areas that lost their last covering decision, plus the remaining covered/uncovered counts. The CLI prints a `⚠ [component] lost coverage: …` line.
- **Unreviewed-decision count in `advance`.** The ready response carries `agent_decisions_unreviewed` and a hint when agent decisions await promotion.
- **`trurlic gc`.** Reclaims decision debt. Safe mode removes decisions orphaned by a deleted component and reports (without removing) stale decisions and agent decisions older than 90 days that were never promoted; `--aggressive` also removes the stale and old-agent candidates; `--dry-run` reports only. Cascade-blocked candidates are skipped and reported — never silently dropped — and coverage impact is shown per component. CLI only.
- **Bulk agent-decision removal.** `trurlic remove decision --component <c> --agent` removes every agent-attributed decision in a component atomically: cascade is pre-flighted across all candidates, and if any is blocked, none are removed.
- **Hardened duplicate detection.** `record_decision` hard-errors on a choice identical (case-insensitive) to an existing decision in the same component, pointing at `update_decision(mode="revise")`, and warns on high word overlap (Jaccard > 0.7) with a same-component decision.
- **Promote guardrails.** The `update_decision` MCP tool description now explicitly prohibits autonomous promotion — agents must never call `mode="promote"` without the user's explicit review and confirmation. `AGENT_PROTOCOL` carries the same prohibition. The ready-response hint and context-brief call-to-action now address the user, not the agent.
- **Map decision panel shows code refs, attribution, and revision count.** The decision detail view now renders `code_refs` as monospace chips in `file::symbol` format, an amber "agent · unreviewed" attribution badge for agent-authored decisions, and a "Revised N×" indicator when a decision has revision history. The REST API response includes `attribution` and `revision_count` fields. TypeScript types updated with `CodeRefData` interface.

### Changed

- **`get_context` health field renamed: `stale` → `orphaned_refs`.** The term "stale" previously described two unrelated concepts — workflow staleness (decisions older than the threshold, driving `DriftCheck`) and reference orphaning (all `code_refs` point at deleted files). The health payload field, brief marker (`⚠ ORPHANED REFS`), gc report section title, and CLI help text now use "orphaned refs" for the reference-deletion concept, reserving "stale" exclusively for age-based workflow staleness.
- `advance()` signature: added `mode: Option<Mode>` parameter.
- `build_step_prompt()` signature: added `mode: Mode` parameter.
- `build_step_prompt()` signature: added `now: DateTime<Utc>` parameter. Prompt generation is now a pure function — callers at system boundaries (MCP, session) inject `Utc::now()` rather than the function reading the clock internally.
- `get_step_prompt` MCP tool: `mode` is now a required parameter.
- `advance` MCP tool: `mode` is optional — omitting it triggers the mode gate.
- Response JSON includes `mode` field alongside `step`, `ready`, and `requires_user_input`.
- `update_decision` modes are now `revise` and `promote`. The map `PUT /api/decision/:name` endpoint maps its request body to a revise.
- Loading a design session drops any recorded-decision names whose decisions no longer exist in the graph.
- **`trurlic gc` defaults to dry-run.** `gc` now reports what would be reclaimed without writing by default. Pass `--apply` to perform removals. The former `--dry-run` flag is accepted as a hidden no-op for one release. `--aggressive --apply` requires `--yes` in non-interactive environments (piped output, CI); on a TTY it prompts for confirmation.

### Removed

- **`validate_consistency` MCP tool.** Every MCP write already validates the full graph fail-closed server-side, so an agent calling `validate_consistency` in normal operation learns nothing a write wouldn't tell it. Its one niche — diagnosing external file edits — is served by `trurlic check` (human) and the file watcher (server). Each tool schema costs context tokens in every agent session, on every client, forever. The underlying `graph().validate()` remains — it is the write-path validator and `trurlic check`'s engine.
- **`Supersedes` edge type.** In-place revision keeps prior versions inside the decision file, so a superseding edge to an old node no longer exists. Every read path returns exactly the active decisions with no filtering.
- **`amend` and `supersede` update modes.** Replaced by `revise` (which always records history) and `promote`. `update_decision(mode="amend")` and `update_decision(mode="supersede")` now return a clear invalid-mode error.

### Fixed

- **Review no longer loops forever on DriftCheck.** Staleness is now computed from `Decision::last_touched()` — the latest revision timestamp if revised, otherwise `created` — instead of the immutable `created` date. A revised decision clears staleness. Additionally, `deduce_review` now gates `DriftCheck` on `completed_steps`, matching the project-scope behavior and allowing progression when stale decisions are confirmed unchanged. The stale-decisions assessment payload now includes both `created` and `last_touched` for UI transparency.
- **Batch decision removal is now cascade-safe.** `gc` and `remove decision --agent` pre-flight the whole set with a batch-aware cascade that reaches a fixed point: co-removed dependents and pattern members no longer block one another, while removing two members of a shared pattern can no longer silently drop it below its two-member minimum. Previously each candidate was checked against the pre-batch graph, so a batch could commit a graph that `trurlic check` rejects.
- **`supersedes` edges are migrated away, not left to break loading.** The on-disk format is bumped to `0.4.0`. A store written by 0.2.0 could carry a `supersedes` edge in `graph.toml`; a typed read now rejects that whole file, so `trurlic migrate` strips retired edge kinds before rebuilding the index. Without the version bump, `migrate` reported "already up to date" and the store stayed unloadable.
- **Lost-coverage reports account for project-wide rules.** `remove_decision`, `remove decision --agent`, and `gc` compute erased concern coverage against the same baseline as `get_context` (component decisions **plus** project rules), so a concern a project rule still covers is never falsely reported as lost.
- **Project-level `advance` ready responses carry the agent-review hint.** A ready `component="project"` response now includes `agent_decisions_unreviewed` and `hint`, matching component-level responses, so unreviewed agent-authored project rules aren't silently exempt from review.
- **Duplicate-decision detection is whitespace-insensitive.** The hard block on restating an existing decision's choice normalizes whitespace as well as case, so a trailing or doubled space can't slip a near-duplicate past it.
- **Map `PUT /api/decision/:name` returns 404**, not 500, for an unknown decision, and 400 for invalid input.
- **Agent-mode inference no longer dead-ends on `Learn`.** `infer_task_type` is now mode-aware: a registered component with zero decisions and no task infers `Bootstrap` in agent mode (autonomous extraction) instead of `Learn` (which requires interactive mode). Interactive mode behavior is unchanged.
- **Feature and review workflows no longer loop on `CoverConcerns` / `CoverageAudit`.** `deduce_feature` now gates both `CoverConcerns` branches (task-relevant and majority-threshold) on `completed_steps`, and `deduce_review` gates its `CoverageAudit` branch the same way. Previously, if a recorded decision's text didn't hit the concern keyword list, the uncovered count never shrank and the state machine returned the same step forever.
- **`advance` is pure again — the wall clock is injected, not read.** Staleness (decisions older than the threshold) is now computed from a `now` the caller supplies, so `advance` is a deterministic function of `(graph, now)`. Reading `Utc::now()` internally made the same graph return different steps as the calendar advanced (a healthy component silently flipping to `review` on day 90), violating the purity invariant and the determinism the engine promises.
- **Batch decision removal is fail-closed at the store boundary.** `remove_decisions` now compares the graph's error set before and after removal and refuses any removal that introduces a *new* violation (e.g. dropping a pattern below its two-member minimum), while still tolerating pre-existing errors so the collector can repair an already-broken store. Safety no longer rests solely on each caller's pre-flight.
- **`revise` cannot manufacture a duplicate decision.** Revising a choice into a restatement of another decision in the same component is now rejected at the store layer — the same guard `record_decision` enforces — so neither the MCP nor the map transport can fork two nodes onto identical choice text.
- **`revise` of a missing decision is a 404, not a 400.** The existence check now precedes body-shape validation, so an empty-bodied revise of an absent decision surfaces `DecisionNotFound` (→ 404) rather than a validation error.
- **`trurlic migrate --dry-run` no longer crashes on a retired edge.** The preview parses `graph.toml` loosely (like the apply path) instead of a typed read that a `supersedes` edge — the very thing migration repairs — would reject, and it now reports how many retired edges would be stripped.
- **`migrate` is crash-safer and its backup is consistent.** The recovery backup is copied under the store lock (no torn snapshot from a concurrent writer), and retired edges are stripped before the version bump so an interrupted run leaves a loadable store rather than one bricked on an unknown edge kind. The apply path reports the count of edges it removed.
- **Staleness / orphaned-reference detection is deduplicated and I/O-robust.** The "all code references deleted" predicate lives once in `store` (`decision_refs_all_missing`), shared by the context health report and `gc`, and uses `try_exists` so a permission or mount error never misreports a live file as deleted and drives a decision to be flagged or collected.
- **`CodeRef` path validation rejects Windows drive-letter paths.** `C:/Users/x`, `c:/file.rs`, and bare `D:` forms are now rejected by `validate_code_ref` on all platforms, preventing `Path::join` from yielding an absolute path that escapes the project root on Windows. The string-level check (first segment ending with `:`) catches drive letters even on Unix builds, which matters because stores are git-shared across OSes. A colon in a later path segment (`src/a:b.rs`) remains valid.
- **Unknown `step_evidence` keys are now rejected with a clear error.** Previously a typo in a step name (e.g. `designcheck` instead of `design_check`) was silently accepted, matched nothing, and caused the state machine to return the same step indefinitely. Now `advance()` validates all `step_evidence` keys against `Step::ALL_NAMES` in both agent and interactive modes, returning an error that names the offending key and lists all valid step names.
- **Walk-decisions prompt no longer falsely labels `history[0]` as "original".** History is a ring buffer capped at 20 entries; after eviction, `history[0]` is the earliest *retained* version, not the original. The label is now `earliest recorded:` unconditionally, which is truthful regardless of buffer state.

### Changed (internal)

- `ReviseDecisionParams` no longer carries a `writes_history` flag — whether a revision versions history is derived from whether `choice`/`reason` changed.
- `get_context` computes decision staleness (a per-`code_ref` filesystem stat) only for the full brief, not the lightweight `constraints` depth.

## [0.2.0] — 2026-06-15

### Added

- **Pattern regions on the map.** Convex-hull regions drawn around related decisions, with hit-testing, hover tooltips, click selection, and panel discoverability. LOD-aware labels that truncate at small zoom levels. Warm amber hue palette for visual distinction.
- **Edge tooltips.** Hovering an edge shows an instant tooltip with the connection kind label, rendered as a background pill for legibility.
- **Resizable detail panel.** Drag handle on the panel edge, back-navigation breadcrumb, and a collapse toggle. Tag pills replaced with a collapsible popover dropdown.
- **Loading and error states.** The map now shows a spinner during initial graph fetch and a clear error message on failure, instead of a blank canvas.
- **`trurlic migrate` CLI command.** Upgrades `.trurlic/` stores across format versions. Atomic backup, dry-run preview, symlink-safe traversal, and TOCTOU-resistant file operations. Graph hashes rebuilt after migration round-trips.
- **Gemini provider.** Google Gemini support via the native `generativelanguage.googleapis.com` API. Uses Gemini's native request format (not OpenAI-compatible). Default model: `gemini-2.5-flash`. Configure with `-p gemini` and `GEMINI_API_KEY`.
- **Ollama provider.** Local LLM support via Ollama's OpenAI-compatible API. No API key required — connects to `http://localhost:11434` by default. Default model: `llama3.1`. Configure with `-p ollama`.
- **Custom provider.** Any OpenAI-compatible endpoint via `CUSTOM_BASE_URL` and `CUSTOM_API_KEY`. Configure with `-p custom`.
- **MCP protocol version `2025-11-25`.** Upgraded from `2024-11-05`.
- **MCP tool annotations.** All tools now include `readOnlyHint`, `destructiveHint`, and `openWorldHint` annotations per the MCP 2025-11-25 specification, enabling clients to make informed decisions about tool invocation.
- **`trurlic install --ide <ide>`.** Writes MCP server configuration for 11 IDEs: Cursor, Claude Code, Windsurf, Cline, GitHub Copilot, Claude Desktop, Codex CLI, OpenCode, OpenClaw, Hermes Agent, and Antigravity CLI. Supports `--dry-run` to preview config and `--binary-path` to override the embedded binary path.
- **Comprehension gates.** `SummaryGate` step added to Feature, Learn, and Review workflows — the developer must summarize their understanding before the workflow advances. `UserExplains` step added to Learn flow so the user describes the component from memory before seeing code.
- **Step evidence.** Gated (interactive) steps now require evidence of user involvement (≥20 bytes) instead of bare step names. Prevents agents from rubber-stamping design gates with empty strings. `advance()` accepts a `step_evidence` object (key → evidence text) replacing the `completed_steps` array. `requires_user_input` field in advance responses signals which steps need human input.
- **Decision attribution.** `Attribution` enum (`User` | `Agent`) on every decision tracks whether it was authored by a human or autonomously. Agent-attributed decisions display "(agent — unconfirmed)" in context briefs. Store `FORMAT_VERSION` bumped to 0.3.0.

### Fixed

- **Map dark mode.** Shifted from warm brown to neutral blue-gray palette. Fixed stale color references, badge contrast, edge label shadows, and minimap sizing.
- **Arrowhead alignment.** Edge arrowheads now intersect rectangular node borders correctly via ray-rect intersection, instead of pointing at the center.
- **Frontend XSS hardening.** `esc()` utility now escapes quotes to prevent attribute injection. Extracted into a shared module with test coverage.
- **Command palette crash.** Fixed a crash when opening the command palette with no prior selection, along with `removeNode` bugs and a migrate panic.
- **Map layout polish.** Search bar and hint overlay positioned relative to the canvas area. Focus-visible styles restored on overlay close. Tag popover checkboxes and viewport clamping fixed.
- **Migrate safety.** Closed a TOCTOU race in backup creation, partial backups cleaned on failure, symlinks skipped during backup traversal, and dry-run reporting for `graph.toml` fixed.
- **Provider security.** The intermediate `Bearer <token>` string in the OpenAI client is now wrapped in `Zeroizing<String>`, matching the Anthropic client's zero-on-drop guarantee.
- **Bootstrap component targeting.** `ExtractDecisions` step now uses the correct inner component field instead of always referencing "project".
- **Advance loop termination.** Added completed-step guards in `deduce_harden` and `deduce_new_component` to prevent infinite `CoverConcerns` loops when decisions don't match concern keywords. Bootstrap loops bounded to 200 iterations.
- **Control-char bypass.** Array parameters in MCP write tools (`alternatives`, `depends_on`, `tags`) now validate for control characters, closing a bypass that scalar fields already blocked.
- **Panic path elimination.** `unreachable!()` calls in workflow action dispatch and MCP tool dispatch replaced with safe fallbacks — server no longer crashes on classification/dispatch desync.
- **Session hardening.** Deterministic serialization via `BTreeSet` instead of `HashSet` for completed steps. Round-trip verification on session save. Symlink-safe file traversal. Message count warning at 80 messages. Session context refactored out of nested loops.
- **Exhaustive cascade matching.** Wildcard arms in `check_decision_cascade` and `check_component_cascade` replaced with explicit `(EdgeKind, Direction)` enumeration so the compiler catches new variants.
- **Type-safe parameters.** Opaque `bool` parameters replaced with enums: `SessionMode` (`Fresh` | `Continue` | `Revisit`) and `ApiVariant` (`Standard` | `OpenRouter`).
- **Advance purity.** Removed `env::var_os()` and `eprintln!()` debug calls from `advance()`, restoring its documented pure-function contract.
- Validation messages use `as_str()` instead of `{:?}` Debug formatting.
- `sanitize()` no longer appends ellipsis on control-char removal (only on truncation).
- MCP `tool_result()` logs serialization failures to stderr instead of silently returning empty JSON.
- Map API validates NaN/Infinity in layout positions, returns 500 on layout save failure, and uses atomic temp-file-then-rename for `layout.json`.
- CLI `--continue` and `--revisit` flags marked mutually exclusive.
- Added missing MIME types in map embed (ico, json, map, mjs, wasm, woff).

### Performance

- Cache edge pair set per frame and pattern convex hulls to avoid recomputing on every render. Cache theme media-query result instead of polling.
- Pre-compute decision word sets once per decision in concern coverage instead of per (decision × concern) pair (~10× fewer allocations).
- Pre-size `HashMap`/`HashSet`/`Vec` collections across store, MCP, and workflow modules. Replace `format!()` haystack allocation in `check_pattern` with direct field splitting.
- Borrow index strings in the intern pool instead of cloning into `HashMap` keys. Move hash strings instead of cloning in `load_graph_index`.
- Fix `HashMap` overallocation in `to_index()` — pre-size by node count instead of edge count to avoid sparse tables.
- Replace per-request `serde_json::json!({})` with static `LazyLock` in MCP tool dispatch.
- Inline edge lookups in `related_decisions` to avoid intermediate `Vec`s.
- Lazy `ready_action` construction in `advance_project` — JSON only built when needed.
- Remove redundant `content-type` headers in provider HTTP clients.

### Changed

- `advance()` signature: `completed_steps: &[&str]` → `step_evidence: BTreeMap<&str, &str>`.
- Store `FORMAT_VERSION` bumped from 0.2.0 to 0.3.0 (attribution field).

## [0.1.0] — 2026-06-10

First public release. The decision graph format and MCP tool surface may change
in breaking ways before v1.0. Pin to a specific version for production use.

### Scope

Trurlic is an architecture layer for AI-assisted codebases. You record
decisions in a typed graph, reason through them via Socratic design
conversations, and every AI coding agent gets them as hard constraints via MCP
before generating a single line. One decision graph, every agent follows it,
nothing slips through.

v0.1 ships the full decision lifecycle — define, decide, design, bootstrap,
query, visualize — with MCP integration for Claude Code, Cursor, Windsurf, and
any MCP-compatible coding agent.

### Decision store

- TOML-based typed graph stored in `.trurlic/`, git-tracked. Four node types: components, decisions, patterns, and a project root. Five edge types: `belongs_to`, `connects_to`, `depends_on`, `constrains`, and `implements`.
- `graph.toml` compiled edge index, rebuilt deterministically from node files. Human-readable, machine-queryable. Hand-edit a TOML file, run `trurlic check`, the graph reconciles. `--rebuild` reconstructs the full index from node files.
- **Atomic writes.** Serialize → write to temp file → verify round-trip parse → rename into place. `graph.toml` renamed last as the commit point. Interrupted writes are cleaned up on next startup.
- **Fail-closed validation.** Every mutation validates the full graph before touching disk: dangling edge detection, cycle detection, duplicate name checks, schema compliance, reserved name enforcement, input size limits. Invalid writes are refused with a clear error, never silently committed.
- Cross-platform file locking (`fs2`) prevents concurrent CLI + MCP + map mutations from corrupting state.
- Parallel file I/O via `rayon` for `load_state` — node files loaded concurrently, fast even for large graphs.
- BLAKE3 content hashing with tamper detection. `trurlic check` verifies every node file hash against the graph index.
- Cascade analysis for safe removals: `remove_decision` checks for downstream dependencies (`constrains`, `implements` edges) and refuses removal if other nodes depend on it. `remove_component` refuses if decisions reference it.
- Live filesystem watcher (`notify` crate) detects external changes to `.trurlic/` (CLI writes, manual edits, `git checkout`) and reloads state automatically. Shared by the MCP server and map.

### MCP server

- Twelve tools exposed over MCP (stdio transport, protocol version `2024-11-05`):

  | Tool | Purpose |
  |------|---------|
  | `advance` | Compute workflow step, return next action — the orchestration hub |
  | `get_context` | Architectural brief: decisions, rules, related constraints |
  | `check_pattern` | Check if an approach is already covered |
  | `get_architecture` | Full system overview: components, connections, patterns |
  | `get_design_prompt` | Structured prompt for design conversations |
  | `add_component` | Add a component to the graph |
  | `add_connection` | Connect two components |
  | `record_decision` | Record a decision with edges, tags, and rejected alternatives |
  | `record_pattern` | Synthesize a pattern from multiple related decisions |
  | `update_decision` | Amend (typo fix) or supersede (substantive change) |
  | `remove_decision` | Remove with cascade analysis |
  | `validate_consistency` | Full graph integrity check |

- `Arc<RwLock<ProjectState>>` shared with a file watcher thread. Tool calls hold the write lock only for pointer swaps (microseconds). Read queries never block the watcher or other reads.
- Write tools (`record_decision`, `record_pattern`, `update_decision`, `remove_decision`, `add_component`, `add_connection`) acquire an exclusive file lock and run full graph validation before committing.
- Context assembly uses authoritative language (MUST / DO NOT) — constraints, not suggestions. Related decisions from connected components are included transitively.

### Workflow engine

- Seven task types, each with a distinct step sequence:

  | Type | Flow |
  |------|------|
  | `new_component` | DefineScope → CoverConcerns → PatternDetection → SummaryGate → Ready |
  | `feature` | VerifyConstraints → CoverConcerns (focused) → PatternDetection → Ready |
  | `fix` | VerifyConstraints → ImpactCheck → Ready |
  | `learn` | AnalyzeCode → WalkDecisions → PatternDetection → Ready |
  | `review` | WalkDecisions → DriftCheck → CoverageAudit → PatternDetection → Ready |
  | `harden` | CoverageAudit → CoverConcerns (gaps) → PatternDetection → Ready |
  | `bootstrap` | ScanProject → ExtractDecisions → ProjectRules → PatternDetection → Ready |

- Step-by-step orchestration via `advance`: each call returns instructions for exactly one step. The graph is the primary state — the state machine inspects it and deduces which step comes next.
- Concern tracking and pattern detection across decisions. Pattern opportunities surfaced automatically when multiple decisions share a theme.
- Staleness detection for decisions older than 90 days during review workflows.
- Comprehension gates: Socratic checkpoints where the developer articulates understanding before the workflow proceeds.
- Transport-agnostic prompt generation — workflow logic lives in one module, usable from MCP, CLI sessions, or future transports.

### CLI

- `trurlic init` — create `.trurlic/` with project metadata and directory structure.
- `trurlic add component <name> [-d <desc>]` — define a component.
- `trurlic add connection <from> <to>` — connect two components (directional).
- `trurlic rename component <old> <new>` — rename, updating all references atomically (node files, graph index, edge targets).
- `trurlic remove component|decision|connection` — remove with safety checks.
- `trurlic decide <component> --choice "..." --reason "..."` — record a quick decision without the full Socratic flow. Supports `--supersede` and `--alternative`.
- `trurlic design <component>` — Socratic design conversation with `--continue` (resume), `--revisit` (challenge existing decisions), and `--task` (focused mode). Provider selection via `-p` and model override via `-m`.
- `trurlic bootstrap [<component>]` — show bootstrap progress and agent instructions for autonomous architecture extraction. Direct mode with `-p`/`-m` runs the bootstrap via the LLM API.
- `trurlic serve` — start the MCP server on stdio.
- `trurlic map [--port N] [--no-open] [--detach]` — open the interactive graph in the browser.
- `trurlic status` — show component count, decision count, and health.
- `trurlic check [--rebuild]` — validate `.trurlic/` internal consistency. `--rebuild` reconstructs the graph index from node files.

### Map (interactive visualization)

- Canvas-based graph renderer with force-directed layout, level-of-detail scaling, and viewport culling for large graphs.
- WebSocket live sync — changes from the CLI, MCP server, or manual file edits appear in the map instantly via the filesystem watcher.
- Interactive features: drag nodes, hover for details, click to select, multi-select, search across components and decisions, undo/redo, keyboard shortcuts, command palette, breadcrumb navigation, filtering by node type.
- Embedded frontend assets compiled into the binary via `rust-embed` — no external files needed at runtime.
- Token-based authentication for the local web server (cryptographic random token via `rand`, passed as a query parameter on browser launch). Security headers via `tower-http`.
- Diff-based WebSocket updates — only changed nodes and edges are pushed, not the full graph.

### Design conversations

- Socratic design flow powered by `trurlic design`: the LLM asks probing questions, the developer thinks and answers, decisions are recorded immediately after each answer — crash-safe by design.
- Three LLM providers: Anthropic (Claude), OpenAI (GPT), and OpenRouter. Auto-detection from available API keys.
- Session persistence to `.trurlic/state/sessions/` — resume interrupted sessions with `--continue`, revisit existing decisions with `--revisit`.
- API keys sourced from environment variables (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `OPENROUTER_API_KEY`) or a config file at `~/.config/trurlic/config.toml` (must be `chmod 600`).
- Keys zeroed from memory on drop (`zeroize` crate) and never appear in logs, error messages, or debug output. Display and Debug impls show only the last 4 characters.
- SSE streaming for real-time response rendering in the terminal.

### Bootstrap

- Autonomous architecture extraction from existing codebases via `trurlic bootstrap`. The coding agent reads the source code and records components, decisions, and patterns without interactive dialogue.
- Agent-driven workflow via MCP `advance` tool with `task_type="bootstrap"`: scan the project, extract decisions per component, synthesize project rules, detect patterns.
- Direct mode (`-p anthropic`) runs the bootstrap via the LLM API without a separate coding agent.
- Single-component bootstrap: `trurlic bootstrap auth` to extract decisions for one component only.

### Security

- `#![deny(unsafe_code)]` — no unsafe Rust anywhere in the codebase.
- `#![deny(clippy::unwrap_used, clippy::expect_used)]` outside test code — a naked `unwrap`/`expect` in production code is a compile error. `panic = "abort"` in the release profile.
- API keys wrapped in `Zeroizing<String>` at the boundary; zeroed from memory on drop, never logged or displayed.
- Config file permissions enforced: `~/.config/trurlic/config.toml` must be `chmod 600` or the key is rejected.
- Map server: cryptographic random token authentication, CORS configuration via `tower-http`, security headers on all responses.
- `cargo deny` for advisory, license, ban, and source auditing. npm supply chain checks (cve-lite-cli, npm audit, lockfile-lint) for the frontend.
- `overflow-checks = true` in the release profile.

### Build & distribution

- Installer script (`install.sh`) with platform detection, minisign signature verification (fail-closed when `minisign` is absent, bypassable with `TRURLIC_SKIP_SIGNATURE_CHECK=1`), and support for version pinning, custom install directories, and target triple overrides.
- Release binary: `strip = true`, fat LTO, `codegen-units = 1`, `panic = "abort"`.
- Cross-compilation support via `Cross.toml` for `aarch64-unknown-linux-gnu` (image override to Ubuntu 20.04 for glibc ≥2.27).
- Makefile targets: `install`, `setup`, `build`, `build-release`, `test`, `check`, `fmt`, `audit`, `ci`, `clean`, plus frontend-specific variants.
- Git hooks installed via `make setup`.
- Conventional commit conventions with scoped types.

### Testing

- 609 unit tests covering the store (schemas, validation, writes, cascade, graph, queries, state, watcher), MCP server (protocol, tools, context assembly, writes, updates), workflow engine (advance, steps, concerns, task types), session (persistence, extraction, files), CLI commands (init, component, decision, design, query, bootstrap), map (diff, layout, token), and providers (SSE streaming).
- TypeScript frontend tests (force layout, camera, culling, edges, geometry, level-of-detail, graph state, drag, hover, selection, search).
- CodSpeed benchmarks for store operations (via `criterion` / `codspeed-criterion-compat`).

[Unreleased]: https://github.com/trurlic-labs/trurlic/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/trurlic-labs/trurlic/compare/v0.3.2...v0.4.0
[0.3.2]: https://github.com/trurlic-labs/trurlic/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/trurlic-labs/trurlic/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/trurlic-labs/trurlic/releases/tag/v0.3.0
[0.2.0]: https://github.com/trurlic-labs/trurlic/releases/tag/v0.2.0
[0.1.0]: https://github.com/trurlic-labs/trurlic/releases/tag/v0.1.0
