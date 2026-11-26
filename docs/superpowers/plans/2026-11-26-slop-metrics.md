# slop-metrics Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `slop-metrics`, a Rust CLI that prints the skill's JSON metrics contract for the production Rust code under a directory, and wire it into the `slop-free-feature` skill.

**Architecture:** Each file is parsed once with `syn`. Test items and doc attributes are stripped from the AST, and the remaining token stream defines the production lines, the callables (for CC and SLOC) and the clone tokens. Core and local verbosity rules are ast-grep YAML rules, run through the `ast-grep-config` library on the raw source, and their hits are kept only where they land on production lines. Everything is aggregated into one fixed-order JSON object.

**Tech Stack:** Rust (edition 2024, rustc 1.100), `syn` 3 (`full`, `visit`, `visit-mut`), `quote` (for `ToTokens`), `proc-macro2` (`span-locations`), `ast-grep-core` / `ast-grep-config` 0.51, `ast-grep-language` 0.51 (`default-features = false`, `features = ["tree-sitter-rust"]`), `walkdir`, `globset`, `toml`, `serde` + `serde_json`; dev: `tempfile`.

**Spec:** `docs/superpowers/specs/2026-11-26-rust-metrics-design.md`

## Global Constraints

- Crate at `metrics/`, package and binary `slop-metrics`, crate version `0.1.0`. The JSON `version` is `env!("CARGO_PKG_VERSION")`.
- Output: one compact JSON line on stdout, keys in this order: `version, loc, max_cc, high_cc_fns, erosion, verbosity, clone_ratio, lint_ratio, callables`, then `verbosity_local` only when the config defines local rules. Ratios are rounded to 4 decimals with `(x * 10_000.0).round() / 10_000.0`. A ratio whose denominator is 0 is `0.0`.
- Exit codes: 0 success; 1 usage, config or I/O error; 2 a file failed to parse, including a file that isn't UTF-8. On failure nothing goes to stdout, and the error goes to stderr, naming the file, line and column for parse errors.
- There is no compile step, and no clippy or cargo invocation at runtime.
- Output must be deterministic. Files are processed in sorted order, and every set or map that feeds output is a `BTreeSet` or `BTreeMap`.
- Constants: CC threshold `> 10`; clone window `K = 50` tokens; literal placeholder token `"$lit"`.
- Line numbers are 1-based everywhere. syn spans are 1-based, but ast-grep's `Position::line()` is **0-based**, so add 1.
- `.gitignore` and `.ignore` are never read. Symlinks are not followed.

## Review Focus

1. **An empty directory, or one with no `.rs` files,** prints all zeros (`loc: 0`, ratios `0.0`, `callables: 0`) and exits 0. Test it in Task 6.
2. **A `<dir>` that doesn't exist or is a file** exits 1, with nothing on stdout. Test it in Task 6.
3. **A whole file marked `#![cfg(test)]`** contributes nothing. Test it in Task 2.
4. **A file that isn't UTF-8** exits 2 and names the file. Test it in Task 6.
5. **Closures outside any `fn`,** for example in a `static` or `const` initializer, are still callables. Test it in Task 3.

## File structure

```
metrics/
  Cargo.toml
  src/main.rs        CLI: args, exit codes, printing
  src/lib.rs         module list + analyze()
  src/error.rs       Error enum and exit codes
  src/config.rs      slop-metrics.toml
  src/files.rs       file discovery (walk, defaults, globs)
  src/prod.rs        parse, strip tests and docs, production lines, token flattening, test-module paths, macro defs
  src/callables.rs   callables, CC, SLOC
  src/clones.rs      clone detection
  src/rules.rs       ast-grep rules: core (embedded) and local
  src/report.rs      aggregation, Metrics JSON, --detail text
  rules/*.yml        core rules, one per file
  tests/cli.rs       binary-level tests
  tests/fixtures/golden/...  golden fixture crate
```

Unit tests live in each module's `#[cfg(test)] mod tests` and use inline sources through `prod::parse_str`.

---

### Task 1: Crate, errors, config and file discovery

**Files:**
- Create: `metrics/Cargo.toml`, `metrics/src/{main.rs, lib.rs, error.rs, config.rs, files.rs}`

**Interfaces:**
- Produces:
  - `error::Error` with variants `Usage(String)`, `Config(String)`, `Io { path: PathBuf, message: String }`, `Parse { path: PathBuf, line: usize, column: usize, message: String }`. It implements `Display` (`Parse` renders as `{path}:{line}:{column}: {message}`) and `fn exit_code(&self) -> i32`, which returns 2 for `Parse` and 1 otherwise.
  - `config::Config { pub include: Option<GlobSet>, pub exclude: GlobSet, pub local_rules: Option<PathBuf> }`. `local_rules` is absolute.
  - `config::load(root: &Path) -> Result<Config, Error>`. A missing `slop-metrics.toml` gives the default: `include: None`, empty `exclude`, `local_rules: None`.
  - `files::discover(root: &Path, cfg: &Config) -> Result<Vec<PathBuf>, Error>` returns paths relative to `root`, sorted.

- [ ] **Step 1: Write failing tests.** In `config.rs`:
  - `missing_file_gives_default`;
  - `unknown_key_is_config_error`, using `[paths]\nfoo = 1`;
  - `bad_glob_is_config_error`, using `include = ["a/[b"]`;
  - `local_rules_resolved_against_root`.

  In `files.rs`, using `tempfile::TempDir`, build this tree:

  ```
  src/lib.rs, src/a/b.rs, build.rs, tests/t.rs, benches/b.rs,
  examples/e.rs, target/debug/x.rs, .worktrees/c/src/lib.rs,
  src/.hidden/h.rs, notes.txt, crates/xtask/src/main.rs
  ```

  Then test:
  - `default_excludes`: the result is exactly `[crates/xtask/src/main.rs, src/a/b.rs, src/lib.rs]`.
  - `include_narrows`: with `include = ["src"]`, the result is `[src/a/b.rs, src/lib.rs]`.
  - `exclude_widens`: with `exclude = ["crates/xtask/**"]`, xtask is dropped.
  - `gitignore_is_ignored`: write `.gitignore` containing `src/`, and `src/lib.rs` is still found.
- [ ] **Step 2: Run `cargo test --manifest-path metrics/Cargo.toml`.** It should fail to compile, because the modules are missing.
- [ ] **Step 3: Implement.**
  - The config TOML uses `serde` structs with `#[serde(deny_unknown_fields)]`: `[paths] include/exclude: Vec<String>`, `[rules] local: Option<String>`.
  - Each glob pattern `p` is added as both `p` and `p/**`, so directory globs match the files below them.
  - Discovery uses `walkdir` with `follow_links(false)`. It skips any component that starts with `.` and any directory named `target`, `tests`, `benches` or `examples`. It keeps only files ending in `.rs` other than `build.rs`, then applies `include` and `exclude` to the relative path written with `/`.
  - An unreadable directory is `Error::Io`.
  - `main.rs` stays a stub that prints usage.
- [ ] **Step 4: Run the tests.** All pass.
- [ ] **Step 5: Commit** `feat(metrics): crate skeleton, config and file discovery`.

### Task 2: The production model

**Files:**
- Create: `metrics/src/prod.rs`

**Interfaces:**
- Consumes: `Error`.
- Produces:
  - `pub struct ProdFile { pub path: PathBuf, pub source: String, pub ast: syn::File, pub lines: BTreeSet<usize>, pub test_paths: Vec<PathBuf> }`. Here `ast` has test items and `doc` attributes removed. `lines` holds the production lines. `test_paths` lists the files and directories, relative to the root, that this file declares as test modules.
  - `pub struct RawTok { pub text: String, pub is_literal: bool, pub line: usize }`
  - `pub fn tokens(ts: proc_macro2::TokenStream) -> Vec<RawTok>` flattens the stream. A `Group` emits its open delimiter (at `span_open`), its contents, then its close delimiter (at `span_close`). `Delimiter::None` emits no delimiters. Tokens whose span line is 0 (call-site spans) are dropped.
  - `pub fn parse_str(rel: &Path, src: &str) -> Result<ProdFile, Error>`
  - `pub fn parse_file(root: &Path, rel: &Path) -> Result<ProdFile, Error>`. A file that isn't UTF-8 is `Error::Parse` at line 0, column 0, with the message `"not valid UTF-8"`.
  - `pub fn macro_defs(f: &ProdFile) -> Vec<(String, usize)>` returns the name and line of each `macro_rules!` definition.

- [ ] **Step 1: Write failing tests** (`ln(src)` is `parse_str("src/x.rs", src).unwrap().lines` as a `Vec`):
  - `code_lines_only`: in `"//! d\n/// d\nfn a() {\n    // c\n\n    1;\n}\n"`, `ln` is `[3, 6, 7]`. This shows that inner and outer doc comments, comments and blank lines don't count.
  - `cfg_test_mod_dropped`: `"fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\n"` gives `[1]`.
  - `cfg_all_test_dropped`, with `#[cfg(all(test, feature = "x"))]`, gives `[1]`. `cfg_not_test_kept`, with `#[cfg(not(test))] fn c() {}` on lines 2–3, keeps those lines.
  - `test_attrs_dropped`: each of `#[test]`, `#[tokio::test]` and `#[gpui::test]` on an `fn` drops that fn.
  - `nested_test_items_dropped`: an `impl` method marked `#[cfg(test)]` is dropped and its siblings stay.
  - `whole_file_cfg_test`: `"#![cfg(test)]\nfn a() {}\n"` gives `[]` (Review Focus 3).
  - `test_mod_paths`, `#[cfg(test)] mod tests;` declared in:
    - `src/lib.rs` gives `test_paths == [src/tests.rs, src/tests/mod.rs, src/tests]`;
    - `src/foo.rs` gives `[src/foo/tests.rs, src/foo/tests/mod.rs, src/foo/tests]`;
    - `src/foo/mod.rs` gives the `src/foo/tests…` entries;
    - `#[path = "t.rs"]` in `src/lib.rs` gives `[src/t.rs]`;
    - inside an inline `mod a { #[cfg(test)] mod b; }` in `src/lib.rs`, gives `[src/a/b.rs, src/a/b/mod.rs, src/a/b]`.
  - `parse_error_has_position`: `"fn a( {"` is `Error::Parse` with `line == 1`.
  - `macro_defs_listed`: `"macro_rules! m { () => {} }"` gives `[("m", 1)]`.
- [ ] **Step 2: Run the tests.** They fail to compile.
- [ ] **Step 3: Implement.**
  - Parse with `syn::parse_file`.
  - If the file's inner attributes carry a test cfg, keep an empty AST.
  - Otherwise strip with a `syn::visit_mut::VisitMut` that removes test items from every item list (file, inline modules, `impl`, `trait`, and statements in blocks) and removes `doc` attributes everywhere, while recording out-of-line test-module paths. The module path rules are as in the spec.
  - A test cfg means `cfg(...)` whose predicate contains the ident `test` outside any `not(...)`. A test attribute is any attribute whose path's last segment is `test`.
  - `lines` is the set of lines of `tokens(ast.to_token_stream())`.
- [ ] **Step 4: Run the tests.** All pass.
- [ ] **Step 5: Commit** `feat(metrics): production model with test and doc stripping`.

### Task 3: Callables, CC and SLOC

**Files:**
- Create: `metrics/src/callables.rs`

**Interfaces:**
- Consumes: `ProdFile`, `tokens`.
- Produces:
  - `pub struct Callable { pub path: PathBuf, pub name: String, pub line: usize, pub cc: u32, pub sloc: usize }`. `name` is the fn ident, or `"<closure>"`. `line` is the first line of the callable's tokens.
  - `pub fn callables(f: &ProdFile) -> Vec<Callable>`, in source order.
  - `pub fn mass(c: &Callable) -> f64`, which is `cc * sqrt(sloc)`.

- [ ] **Step 1: Write failing tests** (`cc(src)` is the CC of the first callable):
  - `straight_line_is_1`;
  - `if_else_if`: `if a {} else if b {} else {}` gives 3;
  - `if_let` gives 2; `while_and_while_let` gives 3; `for_loop` gives 2; `loop_not_counted` gives 1;
  - `let_else`: `let Some(x) = o else { return };` gives 2;
  - `match_arms`: 4 arms give 4, and 4 arms with 1 guard give 5;
  - `bool_ops`: `a && b || c` gives 3;
  - `question_mark_not_counted`: `f()?;` gives 1;
  - `closure_split`: `fn f() { let g = |x: i32| if x > 0 { 1 } else { 2 }; if true {} }` gives `[f: cc 2, <closure>: cc 2]`;
  - `sloc_shared_line`: in `"fn f(v: &[i32]) {\n    v.iter().map(|x| x + 1).count();\n}\n"`, `f.sloc == 3` and `closure.sloc == 1`;
  - `methods_and_trait_defaults`: `impl` methods and trait methods with bodies are callables, and trait methods without bodies are not;
  - `nested_fn`: an `fn` inside an `fn` is its own callable, and its CC isn't added to the outer one;
  - `closure_in_static`: `static F: fn(i32) -> i32 = |x| x;` gives one `<closure>` callable (Review Focus 5);
  - `macro_body_opaque`: a `macro_rules!` body containing `fn x() { if a {} }` gives no callables;
  - `attrs_not_in_sloc`: `"#[inline]\nfn f() {}\n"` gives `sloc == 1`.
- [ ] **Step 2: Run the tests.** They fail.
- [ ] **Step 3: Implement** with a `syn::visit::Visit` that keeps a stack of open callables.
  - Increments go to the top of the stack.
  - Entering an `ItemFn`, an `ImplItemFn`, a `TraitItemFn` with a body, or an `ExprClosure` pushes a callable.
  - SLOC is the set of lines of the callable's tokens (the signature and the block, or the whole closure, without attributes) minus the tokens inside nested callables. Compare token positions (`LineColumn`) against the nested callables' start and end spans.
- [ ] **Step 4: Run the tests.** All pass.
- [ ] **Step 5: Commit** `feat(metrics): callables with CC and SLOC`.

### Task 4: Clone detection

**Files:**
- Create: `metrics/src/clones.rs`

**Interfaces:**
- Consumes: `ProdFile`, `tokens`.
- Produces:
  - `pub const K: usize = 50;`
  - `pub fn clone_tokens(f: &ProdFile) -> Vec<RawTok>`: the file's tokens minus every `Item::Use`, at any depth, with each literal's `text` set to `"$lit"`.
  - `pub fn clone_lines(files: &[ProdFile]) -> BTreeSet<(PathBuf, usize)>`

- [ ] **Step 1: Write failing tests.** Build fixtures from a helper `stmts(n)`, which generates `n` distinct statements of a known token count, for example `let a0 = b0.c0();` with distinct idents.
  - `literal_only_difference_is_clone`: two files with the same 60-token body, differing only in string and number literals, flag every line of both bodies.
  - `renamed_is_not_clone`: the same bodies with one ident renamed every 10 tokens flag nothing.
  - `threshold_49_vs_50`: a shared run of exactly 50 tokens in two files is flagged, and one of 49 tokens is not.
  - `periodic_stretch`: one file holds the unit `.child(Label::new("x"))`, which is 11 tokens because `::` is two puncts, repeated r times between distinct tokens. With r = 9 (99 tokens) there are no clone lines. With r = 10 (110 tokens) there are some, because two windows of 50 that start 55 tokens apart need 105 tokens.
  - `use_items_ignored`: two files sharing an identical 60-token `use` list flag nothing.
  - `within_one_file`: the same 60-token block twice in one file, far apart, flags both.
- [ ] **Step 2: Run the tests.** They fail.
- [ ] **Step 3: Implement.**
  - Hash every K-window per file.
  - Group windows by hash, and confirm equality by comparing the token texts, so collisions never create clones.
  - In each group, scan occurrences in (path, start) order and pick greedily the occurrences that don't overlap those already picked in the same file. Occurrences in different files never overlap.
  - If at least 2 are picked, mark the lines of **all** occurrences in the group.
- [ ] **Step 4: Run the tests.** All pass.
- [ ] **Step 5: Commit** `feat(metrics): token-window clone detection`.

### Task 5: Rules (core and local)

**Files:**
- Create: `metrics/src/rules.rs`, `metrics/rules/{allow-lint, manual-collect, manual-fold, empty-guard, needless-collect, manual-let-else, string-new, clone-then-borrow}.yml`

**Interfaces:**
- Consumes: `ProdFile`, `Error`.
- Produces:
  - `pub struct Rules`, which wraps `Vec<ast_grep_config::RuleConfig<ast_grep_language::Rust>>`.
  - `pub fn core() -> Rules` loads the embedded YAML (`include_str!`) and panics on a bad core rule. Its unit tests prove it parses.
  - `pub fn load_local(dir: &Path) -> Result<Rules, Error>` reads every `*.yml` and `*.yaml` in `dir` in sorted order. A rule that fails to parse, a non-Rust language, or a missing directory is `Error::Config`.
  - `pub struct Hit { pub rule: String, pub path: PathBuf, pub line: usize }` (one per flagged line).
  - `pub fn scan(rules: &Rules, f: &ProdFile) -> Vec<Hit>` runs over `f.source` and keeps only lines in `f.lines`.

- [ ] **Step 1: Write failing tests.** Each rule gets a positive and a negative test. `hits(src)` is the set of hit lines for that rule.
  - `allow-lint`:
    - flags `#[allow(dead_code)]`, `#[expect(unused)]` and `#![allow(clippy::all)]`;
    - doesn't flag `#[derive(Debug)]`;
    - doesn't flag an `#[allow]` inside a `#[cfg(test)] mod`, which tests the production-line filter.
  - `manual-collect`:
    - flags `let mut v = Vec::new();\nfor x in xs {\n    v.push(x * 2);\n}`, with lines including the `for` line, and the same with `String::new()` and `push_str`, and with `HashMap::new()` and `insert`;
    - doesn't flag a loop that also does something else (`if x > 0 { v.push(x) } else { log(x) }`).
  - `manual-fold`:
    - flags `let mut s = 0;\nfor x in xs {\n    s += x;\n}`;
    - doesn't flag `s += x` when the loop body has other statements.
  - `empty-guard`:
    - flags `if !v.is_empty() {\n    for x in &v { f(x); }\n}`;
    - doesn't flag it when the `if` has an `else` or another statement.
  - `needless-collect`:
    - flags `xs.iter().collect::<Vec<_>>().len()`, `.iter()` and `.into_iter()`;
    - doesn't flag `let v: Vec<_> = xs.iter().collect();`.
  - `manual-let-else`:
    - flags `let x = match o { Some(x) => x, _ => return };`, including the `None =>` form;
    - doesn't flag a match whose other arm doesn't diverge.
  - `string-new`:
    - flags `String::from("")` and `"".to_string()`;
    - doesn't flag `String::from("a")`.
  - `clone-then-borrow`:
    - flags `f(&x.clone())`;
    - doesn't flag `f(x.clone())`.
  - **Mechanics:**
    - `line_numbers_one_based`: a hit on the first line of the source has `line == 1`.
    - `multi_line_match_flags_each_line`: a hit spanning 3 lines gives 3 `Hit`s.
    - `local_rules_load`: a valid rule in a temp dir loads, a `language: python` rule is `Error::Config`, and a missing dir is `Error::Config`.
- [ ] **Step 2: Run the tests.** They fail.
- [ ] **Step 3: Write the rule YAML files and `rules.rs`.**
  - Parse with `ast_grep_config::from_yaml_string::<Rust>(yaml, &GlobalRules::default())`.
  - Match with `Rust.ast_grep(&f.source).root().find_all(&rule.matcher)`, using `LanguageExt`.
  - Each match flags lines `start_pos().line() + 1 ..= end_pos().line() + 1`.
  - The rule `id` is the hit's `rule`.
- [ ] **Step 4: Run the tests.** All pass.
- [ ] **Step 5: Check the rules against default clippy.** Create a scratch crate in the session scratchpad, not in the repo, with one function per positive fixture. Run `cargo clippy -- -D warnings` with no extra lint flags. Delete any rule whose fixture default clippy already rejects, together with its tests. Record which rules survived in the commit message.
- [ ] **Step 6: Commit** `feat(metrics): core ast-grep rules and local rule loading`.

### Task 6: Analysis, JSON, `--detail`, CLI and golden test

**Files:**
- Create: `metrics/src/report.rs`, `metrics/tests/cli.rs`, `metrics/tests/fixtures/golden/` (files below)
- Modify: `metrics/src/main.rs`, `metrics/src/lib.rs`

**Interfaces:**
- Consumes: everything above.
- Produces:
  - `#[derive(Serialize)] pub struct Metrics { version: &'static str, loc: usize, max_cc: u32, high_cc_fns: usize, erosion: f64, verbosity: f64, clone_ratio: f64, lint_ratio: f64, callables: usize, #[serde(skip_serializing_if = "Option::is_none")] verbosity_local: Option<f64> }`
  - `pub struct Analysis { pub metrics: Metrics, pub callables: Vec<Callable>, pub clone_lines: BTreeSet<(PathBuf, usize)>, pub hits: Vec<Hit>, pub local_hits: Vec<Hit>, pub macros: Vec<(PathBuf, String, usize)> }`
  - `pub fn analyze(root: &Path) -> Result<Analysis, Error>`. It loads the config, discovers the files, parses them all, then drops any file equal to or under a `test_paths` entry of another file, and computes the metrics as the spec defines them.
  - `pub fn render_detail(a: &Analysis) -> String`
  - CLI:
    - `slop-metrics <dir>` prints `serde_json::to_string(&metrics)` followed by a newline;
    - `--detail` prints the detail text instead;
    - `--version` prints `slop-metrics 0.1.0`;
    - anything else is usage, exit 1.

**The golden fixture** (exact contents, line numbers matter):

`metrics/tests/fixtures/golden/src/lib.rs`:
```rust
//! Crate docs.
mod util;

/// Classifies a number.
pub fn classify(n: i32) -> &'static str {
    if n < 0 {
        "negative"
    } else if n == 0 {
        "zero"
    } else {
        "positive"
    }
}

pub fn evens(xs: &[i32]) -> Vec<i32> {
    xs.iter().copied().filter(|x| x % 2 == 0).collect()
}

#[cfg(test)]
mod tests;
```

`metrics/tests/fixtures/golden/src/util.rs`:
```rust
#[allow(dead_code)]
pub fn label(code: u8) -> &'static str {
    match code {
        0 => "ok",
        1 => "warn",
        2 => "error",
        _ => "unknown",
    }
}

pub fn grade(score: u8) -> char {
    match score {
        90..=100 => 'A',
        80..=89 => 'B',
        70..=79 => 'C',
        60..=69 => 'D',
        50..=59 => 'E',
        40..=49 => 'F',
        30..=39 => 'G',
        20..=29 => 'H',
        10..=19 => 'I',
        1..=9 => 'J',
        _ => 'Z',
    }
}
```

These files must exist but must not be measured:
- `src/tests.rs`: `use super::*;\n#[test]\nfn t() { assert_eq!(classify(1), "positive"); }`
- `tests/e2e.rs`: `#[test]\nfn e() {}`
- `examples/skip.rs` and `.hidden/skip.rs`: each `pub fn skipped() { if true {} }`

Hand-computed expectations:
- loc is 13 (lib.rs: lines 2, 5–13 and 15–17) plus 24 (util.rs: lines 1–9 and 11–25), which is 37.
- The callables are:

  | callable | CC | SLOC |
  |---|---|---|
  | classify | 3 | 9 |
  | evens | 1 | 3 |
  | the closure | 1 | 1 |
  | label | 4 | 8 |
  | grade | 11 | 15 |

- That gives 5 callables, max_cc 11 and high_cc_fns 1.
- erosion = 11·√15 / (9 + √3 + 1 + 4·√8 + 11·√15) = 0.64895…, which is 0.649.
- There are no clones (the periodic arms come to 90 tokens, below the 104 needed).
- allow-lint flags util.rs line 1, so lint_ratio = verbosity = 1/37, which is 0.027.

- [ ] **Step 1: Write failing tests in `tests/cli.rs`,** using `env!("CARGO_BIN_EXE_slop-metrics")`:
  - `golden`: stdout equals exactly `{"version":"0.1.0","loc":37,"max_cc":11,"high_cc_fns":1,"erosion":0.649,"verbosity":0.027,"clone_ratio":0.0,"lint_ratio":0.027,"callables":5}\n`, with exit code 0.
  - `deterministic`: two golden runs give the same bytes.
  - `empty_dir_all_zero`: `{"version":"0.1.0","loc":0,"max_cc":0,"high_cc_fns":0,"erosion":0.0,"verbosity":0.0,"clone_ratio":0.0,"lint_ratio":0.0,"callables":0}\n` (Review Focus 1).
  - `missing_dir_exit_1` and `file_as_dir_exit_1`: empty stdout (Review Focus 2).
  - `parse_error_exit_2`: `src/lib.rs` = `fn a( {` gives exit 2, empty stdout, and stderr containing `src/lib.rs:1:`.
  - `non_utf8_exit_2`: a file with the bytes `[0xff, 0xfe]` gives exit 2, and stderr names it (Review Focus 4).
  - `bad_config_exit_1`.
  - `local_rules_add_key`: a temp project with a local rule matching `todo!()` and one production `todo!()` outputs a `verbosity_local` key as the last key, and `verbosity` is unchanged from the same project without the config.
  - `detail_sections`: `--detail` on golden contains `grade`, `util.rs:11`, `allow-lint` and `util.rs:1`.
  - `version_flag`: `--version` prints `slop-metrics 0.1.0`.
- [ ] **Step 2: Run `cargo test --manifest-path metrics/Cargo.toml --test cli`.** It fails.
- [ ] **Step 3: Implement `report.rs` and `main.rs`.**
  - Rule lines and clone lines are `(path, line)` sets, and verbosity is the size of their union divided by loc.
  - `--detail` has four sections:
    - the 10 callables with the highest mass, written `path:line name cc=… sloc=… mass=…`, ties broken by path then line;
    - the clone regions, each a run of consecutive clone lines written `path:start-end`;
    - the rule hits, written `rule path:line`, from core and local rules;
    - the macro definitions.
- [ ] **Step 4: Run the full suite with `cargo test --manifest-path metrics/Cargo.toml`, then `cargo clippy --manifest-path metrics/Cargo.toml --all-targets -- -D warnings` and `cargo fmt --manifest-path metrics/Cargo.toml --check`.** All are clean.
- [ ] **Step 5: Commit** `feat(metrics): analysis, JSON output, --detail and CLI`.

### Task 7: Wire into the skill

**Files:**
- Modify: `README.md` (the "Metrics contract (step 3, to build)" section, item 3 of "Use it in a project", and Layout), `skills/slop-free-feature/evaluate.md` (stages 1–3 and the log record), `skills/slop-free-feature/SKILL.md` only if it calls the metrics command optional

- [ ] **Step 1: README.**
  - Rename the section to "Metrics".
  - Document `cargo install --path metrics`, `slop-metrics <dir>` and `--detail`.
  - Copy the output example and the key list from the spec's Output section.
  - Add one line per definition (loc, CC, erosion, clones, verbosity, local rules) with a pointer to the spec for the full definitions.
  - Document the `slop-metrics.toml` example.
  - Set the contract line to `- Metrics: `slop-metrics .``.
  - Add `metrics/` to Layout.
- [ ] **Step 2: `evaluate.md` stage 1.** Extend check 1 as the spec's "Changes to the skill" lists:
  - the `git diff --quiet` over the gate paths, plus `slop-metrics.toml`, the local rules directory, `clippy.toml`, `.clippy.toml`, `rustfmt.toml` and `.cargo/config.toml`;
  - plus a comparison of the `[lints]` and `[workspace.lints]` tables of every `Cargo.toml` between `feat/<slug>` and the candidate, for example `git show <rev>:<path>` piped into a `toml`-aware one-liner. Any difference gives `fail:gate-edited`.
- [ ] **Step 3: `evaluate.md` stage 2 and 3.**
  - Add table rows for `lint_ratio` and `callables`, and for `verbosity_local` when it's present.
  - In stage 3, add "Run `slop-metrics <worktree> --detail` to see the heaviest functions, the clone regions and the rule hits."
  - Drop the fallback sentence about having no metrics command only if it is still there. It may already be gone.
- [ ] **Step 4: `evaluate.md` log record, schema 3.**
  - Change `"schema": 2` to `3`.
  - The `abs` examples list all numeric keys.
  - Add field-table rows: `abs` is every numeric key of the metrics JSON except `version`; `delta` is `candidate − base` per key present in both; keys missing from either side are omitted, not null.
  - Add one sentence: schema-2 records stay valid, and readers check `schema` first.
- [ ] **Step 5: Verify.**
  - Run `cargo install --path metrics` and `slop-metrics metrics/tests/fixtures/golden`, and check the output matches the golden JSON.
  - Grep the skill files for `metrics command` and make sure every mention matches.
- [ ] **Step 6: Commit** `docs: wire slop-metrics into the skill (schema 3 log)`.

### Task 8: Calibration run (report only, nothing committed unless something changes)

- [ ] **Step 1:** Run `time slop-metrics ~/repos/IFC-Language-Server` and `time slop-metrics ~/repos/ifcui`, then run each twice and `diff` the outputs. Expected: exit 0, each under 10 s, identical outputs.
- [ ] **Step 2:** Run `--detail` on both and read it. For each of the top 5 callables, each of the 5 largest clone regions and each rule hit: is it something a reviewer would call slop or real complexity, or is it a false positive?
- [ ] **Step 3:** Report to the user the JSON for both projects, the timings and the findings from Step 2. If K or a rule misfires, propose the change. Nothing is applied without the user's OK. An approved change gets its own commit, with the fixtures updated, and `version` stays `0.1.0` because nothing has shipped yet.
