# SlopCodeSkill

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
   (Still to build.)
4. **The `slop-free-feature` skill** builds one feature per fresh session:
   1. Brainstorm the feature.
   2. Write one plan.
   3. Write the user-defined acceptance gate first.
   4. Build N candidates in parallel worktrees.
   5. Filter the candidates with gates, then rank them with metrics. The user picks the
      winner.
   6. Document the feature and merge it.

## Layout

```
skills/slop-free-feature/
  SKILL.md              the workflow and its rules
  brainstorm.md         step 1: understand the feature, define the gate
  plan.md               step 2: the plan template and its self-review
  candidate-prompt.md   step 4: worktrees and the implementer prompt
  evaluate.md           step 5: gates, metrics, recommendation, log record
```

## Use it in a project

1. Link the skill into the project:
   `ln -s ~/SlopCodeSkill/skills/slop-free-feature <project>/.claude/skills/`
   It is invoked only by hand, with `/slop-free-feature`.
2. Turn off superpowers for the project, so its session-start hook doesn't start its own
   workflow. In `<project>/.claude/settings.json`:
   ```json
   { "enabledPlugins": { "superpowers@anthropic-plugin-directory": false } }
   ```
3. Add the project contract to the project's `CLAUDE.md`:
   ```markdown
   ## Project contract
   - Spec: `SPEC.md`
   - Feature docs: `docs/`
   - Format: `cargo fmt` · format check: `cargo fmt --check`
   - Check: `cargo check --all-targets`
   - Lint: `cargo clippy --all-targets -- -D warnings`
   - Test: `cargo test` (runs everything, including every feature's end-to-end test)
   - Metrics: `<metrics command> <dir>` (JSON, see below; optional until it exists)
   - Features go through `/slop-free-feature`.
   ```
4. Git-ignore the skill's working folders (`.gitignore`):
   ```
   .worktrees/
   .slop/
   ```
   `.slop/log.jsonl` (the experiment data) stays local to each checkout and is never committed.
   Collaborators collect their logs and merge them outside the repo.
   Back the file up: `git clean -X` or a fresh clone loses it.

## Metrics contract (step 3, to build)

The metrics command takes a directory and prints one JSON object, measured over production
code only (tests excluded):

```json
{"version": "0.1.0", "loc": 0, "max_cc": 0, "high_cc_fns": 0, "erosion": 0.0, "verbosity": 0.0, "clone_ratio": 0.0}
```

Increase `version` whenever a definition changes. The log records it, so data measured
under different definitions never gets mixed.

Extra keys are shown as extra table rows. The definitions follow SlopCodeBench:

- **Erosion** is the share of Σ CC·√SLOC that sits in functions with CC > 10.
- **Verbosity** is the number of lines flagged by lint rules or by clone detection, divided
  by LOC.

## The experiment data

Each finished or abandoned feature appends one record to `.slop/log.jsonl`. The schema is
in `evaluate.md`. A record holds:

- when the feature was built, by whom, and in which project;
- the feature itself, and whether the spec planned it, it was added later, or it changes
  existing behaviour;
- the base's absolute metrics;
- every candidate's gate result, absolute metrics, change from the base, and cost;
- the recommendation, the pick and the outcome.

To merge logs from several people or checkouts:
`cat */.slop/log.jsonl | jq -s 'unique_by([.ts, .author, .feature.slug]) | sort_by(.ts)'`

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
