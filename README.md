# Keel

An experiment in keeping a long-running, agent-built project maintainable. It's motivated by
[SlopCodeBench](https://arxiv.org/abs/2603.24755). That paper found that agent code
degrades with each added feature, and that quality prompts improve only the starting point,
not the rate of decay.

## The approach

1. **Spec first.** Write a spec in the project repo: the tech stack, the basic features, and
   the planned features. Agents read it as context, so they can build the right skeleton
   from the start.
2. **A minimal `CLAUDE.md`.** It holds the code rules, in the style of SlopCodeBench's
   `anti_slop` prompt, plus the project contract below.
3. **Metric tools.** These measure verbosity, erosion and the rest, over production code.
   `keel-metrics` (in `metrics/`) does this for Rust.
4. **The `keel-feature` skill** builds one feature per fresh session:
   1. Brainstorm the feature.
   2. Write one plan.
   3. Write the user-defined acceptance gate first.
   4. Build N candidates in parallel worktrees.
   5. Filter the candidates with gates, then rank them with metrics. The user picks the
      winner.
   6. Document the feature and merge it.

## Layout

```
skills/keel-feature/
  SKILL.md              the workflow and its rules
  brainstorm.md         step 1: understand the feature, define the gate
  plan.md               step 2: the plan template and its self-review
  candidate-prompt.md   step 4: worktrees and the implementer prompt
  evaluate.md           step 5: gates, metrics, recommendation, log record
metrics/                keel-metrics, the metrics command for Rust (see Metrics)
```

## Use it in a project

1. Link the skill into the project, from the project's root:
   ```
   mkdir -p .claude/skills
   ln -s <path to this repo>/skills/keel-feature .claude/skills/keel-feature
   ```
2. Add the project contract to the project's `CLAUDE.md` or `AGENTS.md`:
   ```markdown
   ## Project contract
   - Spec: `SPEC.md`
   - Feature docs: `docs/`
   - Format: `cargo fmt` · format check: `cargo fmt --check`
   - Check: `cargo check --all-targets`
   - Lint: `cargo clippy --all-targets -- -D warnings`
   - Test: `cargo test` (runs everything, including every feature's end-to-end test)
   - Metrics: `keel-metrics .` (JSON, see Metrics below)
   - Features go through `/keel-feature`.
   ```
3. Git-ignore the skill's working folders (`.gitignore`):
   ```
   .worktrees/
   .keel/
   ```
   `.keel/log.jsonl` (the experiment data) stays local to each checkout and is never committed.

## Metrics

`metrics/` holds `keel-metrics`, the metrics command for Rust projects. Install it once:

```
cargo install --path metrics
```

`keel-metrics <dir>` prints one JSON line, measured over the production code under `<dir>`
(tests excluded). It parses source only, never compiles, and runs in seconds:

```json
{"version":"0.2.0","loc":37,"max_cc":11,"high_cc_fns":1,"erosion":0.649,"verbosity":0.027,"clone_ratio":0.0,"lint_ratio":0.027,"callables":5,"test_loc":7}
```

`keel-metrics <dir> --detail` prints a report for reading diffs instead: the heaviest
functions, the clone regions, the rule hits and the macro definitions.

`version` changes whenever a definition, a constant or a core rule changes. The log records
it, so data measured under different definitions never gets mixed. Extra keys are shown as
extra table rows. The definitions follow SlopCodeBench, adapted to Rust:

- **Production code:** every `.rs` file except those under hidden directories, `target/`,
  `tests/`, `benches/` and `examples/`, and `build.rs`. `#[cfg(test)]` items, `#[test]`
  functions and test modules in their own files are excluded too. `.gitignore` is not read.
- **`loc`:** lines holding production tokens. Comments and doc comments don't count.
- **CC:** 1, plus 1 for each `if`, `while`, `for`, `let … else`, match arm after the first,
  arm guard, `&&` and `||`. Every function, method and closure is its own callable.
- **Erosion:** the share of Σ CC·√SLOC that sits in callables with CC > 10.
- **Clones:** windows of 50 tokens that occur at least twice without overlapping, with
  literals normalised. `use` items are ignored. `clone_ratio` = clone lines / loc.
- **`lint_ratio`:** lines flagged by the core ast-grep rules in `metrics/rules/`, divided by
  loc. The rules flag only what default clippy lets through, plus `#[allow]` and `#[expect]`.
- **Verbosity:** (rule lines ∪ clone lines) / loc.
- **`test_loc`:** the one key over test code: lines holding tokens in test items inside
  production files, in test-module files, and in `.rs` files under any `tests/` directory.
  `paths.exclude` applies, `paths.include` doesn't, and test files that don't parse are
  skipped as fixtures. Its change from the base is the test code a candidate added.

The full definitions are in `docs/superpowers/specs/2026-11-26-rust-metrics-design.md`.

A project can add `keel-metrics.toml` at its root:

```toml
[paths]
include = ["crates/*/src"]      # default: everything
exclude = ["crates/xtask/**"]   # added to the default excludes

[rules]
local = ".keel-rules"           # extra ast-grep rules (language: rust)
```

Local rules are reported as `verbosity_local` and never change `verbosity`, so the core
numbers stay comparable across projects.

## The experiment data

Each finished or abandoned feature appends one record to `.keel/log.jsonl`. The schema is
in `evaluate.md`. The record's `skill_version` is `metadata.version` from `SKILL.md`, so
bump it whenever you change a skill file. A record holds:

- when the feature was built, by whom, and in which project;
- the feature itself, and whether the spec planned it, it was added later, or it changes
  existing behaviour;
- the base's absolute metrics;
- every candidate's gate result, absolute metrics, change from the base, and cost;
- the recommendation, the pick and the outcome.

To merge logs from several people or checkouts:
`cat */.keel/log.jsonl | jq -s 'unique_by([.ts, .author, .feature.slug]) | sort_by(.ts)'`

What the data can answer:

- **Clearly** (each feature's other candidates are its comparison):
  - Does best-of-N help? Compare the picked candidate with the mean and the worst of the
    candidates that passed.
  - How large should N be? Look at the spread between candidates.
  - What does it cost? Tokens and time per feature.
  - How often do candidates break earlier behaviour? Count `fail:regression`.
  - Do you trust the recommendation? Compare `recommended` with `picked`.
- **Descriptively:**
  - Does `main` stay healthy over many features? Plot `base.abs` over `ts`.
  - Do `planned` features fit the skeleton better than `added` or `change` ones? Compare
    the change per line added at similar codebase sizes, because planned features tend to
    come first.
- **Not at all:** whether the workflow beats working without it. That needs a control
  condition, for example running the skill on SlopCodeBench problems and comparing it with
  the paper's baseline.

## Status

This is an untested experiment. If candidates keep landing close together, reduce N.

## Licence

Parts of the skill are adapted from obra/superpowers (MIT). See `NOTICE.md`. This
repository has no licence of its own yet.
