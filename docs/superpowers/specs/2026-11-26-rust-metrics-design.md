# keel-metrics: a code-quality metrics tool for Rust projects

Status: approved · 2026-11-26

## Why

The `keel-feature` skill builds every feature 3 times and has to rank the candidates
that pass its gates. Step 5 (`evaluate.md`) ranks them on metrics, and `.keel/log.jsonl`
records the same numbers, so we can later ask whether best-of-N keeps a codebase healthy.
The README defines the contract, but no tool exists yet.

The next projects are written in Rust: a desktop app built on gpui, and a language server
built on tower-lsp. The tool has to give both projects the same definitions, so their logs
can be compared, and it must not penalise either project's normal idioms.

## Goals

- One command, `keel-metrics <dir>`, that prints the README's JSON contract for the
  production Rust code under `<dir>`.
- The definitions follow SlopCodeBench (erosion, verbosity, clone lines), adapted to Rust,
  and are pinned by `version`.
- It is deterministic: the same tree always gives the same bytes.
- It is fast. It parses source and never compiles anything. A gpui project takes minutes
  to build, but this tool should finish in seconds on 50k LOC.
- The core numbers can be compared across projects. Each project can add its own paths and
  extra rules without changing the core numbers.

## Non-goals

- It is not a gate. It never fails a build and has no thresholds. The skill only ranks
  candidates and logs the numbers.
- Its numbers are not comparable with the paper's Python numbers, because the language and
  the rules differ.
- It does not support other languages, and it does not run clippy or any compile step.
- It does not do semantic analysis (types, name resolution or macro expansion).

## Anti-goals (failures even if it "works")

- **Tuning to an idiom.** If the gpui builder chains or the tower-lsp request dispatch had
  to be special-cased out of the core metrics, the numbers would stop meaning the same
  thing across projects. Project-specific handling belongs in the config only, and never
  touches the core keys.
- **Partial numbers reported silently.** If a file fails to parse, the run must fail
  loudly. Numbers that quietly leave out a file are worse than no numbers.
- **Gameable cheaply by a candidate.** A candidate must not be able to improve its numbers
  by editing the metrics config, or by silencing the lint gate with `#[allow]`. See the
  rules and the skill integration below.

## Approaches considered

1. **A Rust CLI built on `syn`, with ast-grep rules (chosen).** One parse per file is used
   for callables, cyclomatic complexity (CC), SLOC, test exclusion and clone tokens. The
   ast-grep rules are embedded in the binary. It is fast, it excludes tests correctly, and
   every definition lives in one codebase, so `version` pins them all.
2. **A Python script gluing existing tools together** (rust-code-analysis, ast-grep CLI,
   jscpd, clippy). It would be quicker to write, but each tool treats tests differently,
   clippy adds compile time, and three external tool versions would shift the numbers.
   Rejected.
3. **Option 1 plus pedantic clippy as extra verbosity rules.** This gives a richer rule set,
   at the cost of compile time and a toolchain dependency. It is deferred, not rejected.

The user picked 1. They also chose one general tool with optional per-project config
over a tool per project.

## Where it lives

The tool is a crate in this repo at `metrics/`, built as the binary `keel-metrics` and
installed with `cargo install --path metrics`. A project's contract line reads
`Metrics: keel-metrics .`

## CLI

```
keel-metrics <dir>            # one JSON object on stdout (the contract)
keel-metrics <dir> --detail   # human-readable report for reading diffs (see below)
keel-metrics --version
```

Exit codes: 0 for success, 1 for a usage or config error, 2 when a file failed to parse.
The parse error names the file and the position. Errors go to stderr, and nothing goes to
stdout on failure.

## Output

```json
{"version": "0.2.0", "loc": 0, "max_cc": 0, "high_cc_fns": 0,
 "erosion": 0.0, "verbosity": 0.0, "clone_ratio": 0.0,
 "lint_ratio": 0.0, "callables": 0, "test_loc": 0}
```

- The keys are emitted in this fixed order, and every key is a scalar. The skill's table
  shows each extra key as one row.
- Ratios are rounded to 4 decimal places. When `loc` or the total mass is 0, the ratio
  is `0.0`.
- `lint_ratio` is the core-rule part of verbosity on its own, and `clone_ratio` is the
  clone part. Both are kept because the paper found that the two parts move very
  differently: clones grew 96% while rule hits barely moved.
- `callables` is the number of callables measured. It is useful context for `erosion`.
- `test_loc` (since 0.2.0) is the only key over test code: lines holding tokens in the
  test items stripped from production files, in test-module files, and in `.rs` files
  under any `tests/` directory (not hidden, `target/`, `benches/` or `examples/`).
  `paths.exclude` applies and `paths.include` does not. Test files that don't parse are
  skipped as fixtures. The skill logs its change from the base as the tests a candidate added.
- `verbosity_local` appears only when the project config defines local rules (see Config).
- `version` is the metrics-definition version. It is the crate version, and it is
  bumped whenever a definition, a constant or a core rule changes.

## What counts as production code

1. **Files.** The tool walks `<dir>` by fixed rules and ignores `.gitignore` and `.ignore`,
   so a candidate cannot hide code from measurement by editing them. Hidden directories
   are skipped. That covers `.git/`, `.keel/` and `.worktrees/`, which holds the
   candidates' copies and must never be counted from the main checkout. Only `*.rs` files
   are read.
   The default excludes are any `target/`, `tests/`, `benches/` and `examples/`
   directory, and `build.rs`. The config can narrow or widen this (see Config).
2. **Items inside a file.** The tool drops any item, at any depth, that is:
   - marked `#[cfg(...)]` with `test` appearing outside a `not(...)`, such as
     `#[cfg(test)]` or `#[cfg(all(test, feature = "x"))]`;
   - marked with an attribute whose path ends in `test`, such as `#[test]`,
     `#[tokio::test]` or `#[gpui::test]`;
   - an out-of-line module declared under a test cfg (`#[cfg(test)] mod tests;`). The
     file it points to is dropped, following Rust's module path rules, including
     `mod.rs` and `#[path = "..."]`.

## Definitions

All line sets are sets of (file, line) pairs.

**Production lines.** These are the lines that hold at least one token of production code,
not counting `#[doc = ...]` attributes. syn turns `///` comments into doc attributes.
Comments and blank lines hold no tokens, so they never count.
`loc = |production lines|`.

**Callables** are `fn` items, methods with bodies in `impl` and `trait` blocks, functions
nested inside other functions, and closures. Each closure is its own callable, as with the
paper's "all callables". Its CC and lines do not count towards the function that encloses
it. This matters for gpui's `cx.listener(move |this, ev, window, cx| ...)` handlers.
Async blocks are not separate callables.

**CC(f)** is 1 plus one for each of these:
- `if` or `if let`, including each `else if`;
- `while` or `while let`, and `for`;
- `let ... else`;
- in a `match` with n arms, n − 1, plus 1 for each arm guard;
- each `&&` and each `||`.

These are not counted: `loop`, the `?` operator, `.unwrap_or` and similar methods, and
calls. Counting `?` would rate idiomatic error propagation as complex.

**SLOC(f)** is the set of production lines holding a token of f's body that is not inside a
nested callable. When a closure starts partway through a line, that line counts for both
the closure and the function around it.

**mass(f)** is CC(f) · √|SLOC(f)|.
**erosion** is Σ mass(f) over the callables with CC(f) > 10, divided by Σ mass(f) over all
callables.
**max_cc** is the largest CC(f), and **high_cc_fns** is the number of callables with
CC(f) > 10. Both use the same threshold of 10, taken from Radon, as the paper does.

**Macros.** syn cannot see into `macro_rules!` bodies or into macro invocations. Their
tokens still count towards `loc` and towards clone detection, but they contribute no
callables or CC. This is a known gap, and `--detail` lists the macro definitions so the
diff reader can see them.

**Clone lines.** These are found by token-window matching over production tokens:
- Tokens come from the production items, minus `use` items and `#[doc]` attributes.
  Import lists repeat across files and are not duplication.
- Literals are normalised to one placeholder token. Identifiers are kept. Copies that
  differ only in literals therefore count as clones, while renamed code does not. This is
  what keeps gpui styling chains from flooding the number.
- Every window of K = 50 consecutive tokens is hashed, within a single file at a time.
- A window whose sequence occurs two or more times anywhere marks the lines of all its
  occurrences, counting every copy.
- Two occurrences of a window count as two only if their token ranges don't overlap.
  That is the only discount. Repetition inside one contiguous stretch does count: about
  100 tokens of periodic code, roughly 10 `.child(Label::new("…"))` rows, gets flagged.
  This is deliberate, because a long hand-written list in gpui usually should be built
  from data, and a block pasted several times in a row must not slip through. *(The
  user's decision; the calibration run on `ifcui` checks how often it fires.)*

**Clone ratio.** clone_ratio = |clone lines| / loc.

**Rule lines** are the lines spanned by a match of a core ast-grep rule, kept only where
they are production lines. lint_ratio = |rule lines| / loc.

**Verbosity.** verbosity = |rule lines ∪ clone lines| / loc. The union deduplicates, as in
the paper.

**Local rule lines.** verbosity_local = |local rule lines| / loc. It is reported
separately and never mixed into `verbosity`.

## Core rule set (starter, version 0.1.0)

Every project's lint gate runs clippy with `-D warnings`, so every candidate that gets
ranked already has no default clippy hits. A core rule is therefore only worth having if
it flags something default clippy lets through. Each rule lives in its own YAML file under
`metrics/rules/`, embedded in the binary, with a positive and a negative fixture.

| id | flags | why |
|---|---|---|
| `allow-lint` | `#[allow(...)]`, `#[expect(...)]` and the crate-level `#![allow(...)]` in production code | silences the gate instead of fixing the code |
| `manual-collect` | `let mut v = Vec::new(); for x in it { v.push(e); }`, and the same with `String` or `HashMap` | rebuilds what `collect` does |
| `manual-fold` | `let mut s = 0; for x in it { s += e; }` | rebuilds `sum` or `fold` |
| `empty-guard` | `if !v.is_empty() { for x in v ... }` with no other statement | a guard around iteration that does nothing (from the paper) |
| `needless-collect` | `.collect::<Vec<_>>()` followed directly by `.iter()`, `.len()` or `.into_iter()` | a pointless allocation (nursery in clippy, so not in the gate) |
| `manual-let-else` | `let x = match o { Some(x) => x, _ => return ... };` | `let else` exists (pedantic in clippy) |
| `string-new` | `String::from("")` and `"".to_string()` | `String::new()` (pedantic in clippy) |
| `clone-then-borrow` | `&x.clone()` passed as an argument | an extra copy |

Before any of these ships, the builder checks it against the current default clippy set
and drops any rule that clippy's default set already covers. The aim is a small rule set
that is precise, not a long one.

## Config (optional): `<dir>/keel-metrics.toml`

```toml
[paths]
include = ["crates/*/src"]      # globs relative to <dir>; default: everything
exclude = ["crates/xtask/**"]   # added to the default excludes

[rules]
local = ".keel-rules"           # directory of ast-grep YAML rules (Rust), optional
```

- Paths define what production code means for the project. Because the base and the
  candidates are always measured with the same config, deltas stay meaningful.
- Local rules feed only `verbosity_local`.
- An unknown key, a bad glob or a rule that fails to parse is a config error, exit 1.
- A gpui example for `.keel-rules` is a styling chain that the theme already provides as
  a helper.

## `--detail` report

The detail report is plain text, for the evaluator reading diffs in step 5. It contains:
- the 10 callables with the most mass, each with its file:line, CC, SLOC and mass;
- the clone groups, as file:line ranges;
- the rule hits, as rule id and file:line;
- the `macro_rules!` definitions.

It is not part of the contract, and its format can change without a version bump.

## Changes to the skill (same change set)

- README: replace "Metrics contract (step 3, to build)" with how to install and use the
  tool, and set the contract line to `Metrics: keel-metrics .`
- `evaluate.md`, stage 1: extend the "untouched" check, next to the gate paths, so that a
  candidate that edits any of these is disqualified (`fail:gate-edited`):
  - `keel-metrics.toml` and the local rule directory;
  - `clippy.toml`, `.clippy.toml`, `rustfmt.toml` and `.cargo/config.toml`;
  - the `[lints]` and `[workspace.lints]` tables of every `Cargo.toml`. These are compared
    as tables, not as files, because candidates may need to add dependencies.

  This closes the ways of silencing the gate that `allow-lint` can't see.
- `evaluate.md`, stage 3: suggest `keel-metrics <worktree> --detail` when reading diffs.
- `evaluate.md`, log record, which becomes schema 3:
  - `abs` holds every numeric key of the metrics JSON. That is everything except
    `version`, which is already logged as `metrics_version`.
  - `delta` holds `candidate − base` for each key present in both.
  - A key that is missing, such as `verbosity_local` in a project without local rules, is
    left out rather than set to null.

  This way the split into `lint_ratio` and `clone_ratio` reaches the experiment data.
  Schema-2 records stay valid, and readers check `schema` first. *(My call.)*
- Accepted hole: a candidate could move production code under an excluded path with
  `#[path = "..."]`. This is rare, and the diff read in stage 3 would catch it.

## Verification

- **Unit fixtures** for:
  - each CC construct;
  - the closure split;
  - each test-exclusion form, including `mod tests;` with `mod.rs` and `#[path]`;
  - doc comments versus code lines;
  - clone detection: literal-only differences are flagged, renamed code is not, and runs
    of 49 versus 50 tokens behave as specified. A periodic stretch is flagged once two of
    its windows stop overlapping (about 2K tokens), and not before;
  - every rule, positive and negative.
- **A golden test:** a small fixture crate under `metrics/tests/fixtures/` with its expected
  JSON checked byte for byte.
- **A calibration run, reported to the user and not committed:** run the tool on the two
  local Rust codebases closest to the coming projects.
  - `~/repos/IFC-Language-Server` (tower-lsp, about 21k lines) and `~/repos/ifcui` (gpui-kit).
  - Read the `--detail` output: do the top-mass callables and the clone groups match what
    a human would call low-quality code?
  - Time the run.
  - Run it twice and diff the outputs to check determinism.
  - If the clone threshold K or a rule misfires, adjust it before 0.1.0 is final.

## Left to the builder

- The crate layout, the module split and the internal names.
- Whether ast-grep runs as a library (`ast-grep-core` / `ast-grep-config` with tree-sitter
  Rust, pinned through `Cargo.lock`), which is preferred, or as a pinned CLI. Rules are
  embedded either way.
- The hashing scheme for clone windows.
- The exact rule YAML, within the table above.
