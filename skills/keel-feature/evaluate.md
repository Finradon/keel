# Evaluate and pick

Tests filter and metrics rank. Never rank a candidate that fails a gate.

## Stage 1: gates (filter)

Run these in each candidate's worktree yourself, in order, and stop a candidate at its first
failure:

1. **Gate files untouched.** The gate files and the files that configure the lint gate and
   the metrics must be the same on `feat/<slug>` and `cand/<slug>-x`:
   ```bash
   git diff --quiet feat/<slug> cand/<slug>-x -- <gate paths> keel-metrics.toml <local rule dir> \
     ':(glob)**/clippy.toml' ':(glob)**/.clippy.toml' ':(glob)**/rustfmt.toml' \
     ':(glob)**/.rustfmt.toml' ':(glob)**/.cargo/config' ':(glob)**/.cargo/config.toml'
   ```
   The `[lints]` and `[workspace.lints]` tables of every `Cargo.toml` must not change either.
   Compare them as tables, not files, because candidates may add dependencies. With
   `tq` = `python3 -c 'import sys,tomllib,json; d=tomllib.load(sys.stdin.buffer); print(json.dumps([d.get("lints"), d.get("workspace",{}).get("lints")], sort_keys=True))'`,
   for each manifest in `git ls-tree -r --name-only cand/<slug>-x | grep -E '(^|/)Cargo.toml$'`:
   - if it exists on `feat/<slug>`, `diff <(git show feat/<slug>:<path> | tq) <(git show cand/<slug>-x:<path> | tq)`
     must print nothing;
   - if the candidate added it (a new crate), its `tq` output must be `[null, null]` or
     `[{"workspace": true}, null]`.

   Any difference is `fail:gate-edited`: editing these files silences the gate or games the
   ranking.
2. **Format check:** the contract's format-check command, such as `cargo fmt --check`.
   Formatting is not fixed for the candidate.
3. **Check and lint:** the contract's check and lint commands, with warnings treated as
   errors.
4. **Full regression suite:** the contract's test command. It runs every earlier feature's
   tests, including their end-to-end tests.
5. **This feature's acceptance gate**, plus any extra verification steps from the plan.
   Stages 4 and 5 are reported separately because "broke something old" and "new feature
   doesn't work" need different fixes.

A candidate that fails any stage is out. Record which stage it failed.

If no candidate passes, don't rank anything. Show the user each candidate's failure and
offer three options:

- give the closest candidate one fix round (see below; not for `fail:gate-edited`);
- revise the plan and rebuild;
- stop.

### Fix round

Dispatch one fresh subagent on that candidate's worktree, with the candidates' model and
this prompt. Add its tokens and duration to the candidate's entry in `cost.json`. When it
returns, run Stage 1 on the candidate again from step 1, and add 1 to its `fix_rounds`.

```text
Agent (general-purpose), model: <same as the candidates>
description: "Fix <slug> candidate <x>"
prompt: |
  A candidate implementation of <feature> in <project> failed one evaluation stage.
  Fix that failure and nothing else.

  Work only in: <absolute path to .worktrees/<slug>-x>  (branch cand/<slug>-x)
  Your shell starts in another checkout of the same repo, so begin every command
  with `cd <absolute path to .worktrees/<slug>-x> && `. The one file you write
  outside the worktree is the report.

  ## Read first
  - The plan: <absolute path to .keel/scratch/<slug>/plan.md>
  - The candidate's report: <absolute path to .keel/scratch/<slug>/report-x.md>
  - CLAUDE.md in the repo. Follow its code rules.

  ## The failure
  Stage: <format | check | lint | regression | acceptance>
  Command: <the command you ran>
  Output:
  <the failing part of the output, verbatim>

  ## Fixed, do not change
  - The interfaces and module boundaries in the plan.
  - The acceptance gate files (<paths>) and the lint, format and metrics configuration.
    Editing them disqualifies the candidate.
  - Existing tests. Fix the code, not the test that fails.

  ## How to work
  1. Reproduce the failure with the command above.
  2. Make the smallest change that fixes it. If that needs a decision the plan doesn't
     make, stop and report BLOCKED.
  3. Run all of these and read their output: <format command>, <check command>,
     <lint command>, <test command>, <gate command>.
  4. Commit to your branch. Do not merge, push or touch other branches. Do not spawn
     subagents.

  ## Report
  Append to the report file what you changed and the output of the commands in step 3.
  Reply in under 10 lines with:
  - Status: DONE | DONE_WITH_CONCERNS | BLOCKED
  - Commits (short SHA and subject)
  - Gate result (one line)
  - Concerns
```

## Stage 2: metrics (rank)

Run the contract's metrics command on `feat/<slug>` (the **base**) and on each candidate
that passed. The base differs from `main` only by the spec entry and the gate test, and
neither counts as production code, so its values describe `main`. Save the raw JSON to
`.keel/scratch/<slug>/metrics-<base|x>.json`. Every key except `test_loc` measures production code only. The base already contains
the gate test, so Δ `test_loc` counts only the tests a candidate added. Report two things for each metric: the
**delta** against the base, and the **absolute value**. A ratio such as erosion can improve
just because the code got bigger, and the absolute numbers expose that.

Table template, one column per candidate (`Gates` filled with example data)

| | a | b | c |
|---|---|---|---|
| Gates | pass | pass | fail: regression |
| Δ LOC (abs) | | | |
| Δ max CC (abs) | | | |
| Δ functions with CC > 10 (abs) | | | |
| Δ erosion (abs) | | | |
| Δ verbosity (abs) | | | |
| Δ clone ratio (abs) | | | |
| Δ lint ratio (abs) | | | |
| Δ callables (abs) | | | |
| Δ test LOC (abs) | | | |

When the project defines local rules, add a `Δ verbosity_local (abs)` row.

## Stage 3: read the diffs

Read the diff of every candidate that passed the gates. Look for:

- logic piled into one existing function, especially `main` or a dispatcher;
- duplicated blocks, and logic that re-implements something the codebase already has;
- error handling that differs from what the plan says;
- code built for features the plan didn't ask for;
- whether the module boundaries leave room for the spec's planned features.

Run `keel-metrics <worktree> --detail` to see the heaviest functions, the clone regions and
the rule hits behind the numbers.

## Recommend, then let the user pick

Show the table, give the diff path for each candidate, and give your recommendation in 2–3
sentences. If the metrics and your reading of the diffs disagree, say so. **The user picks.**

Also report how far apart the candidates were. If all of them landed within a few percent
of each other, say that a smaller N could do for features like this one.

## Log record (schema 4)

In Finish, append one line to `.keel/log.jsonl`. It's a single JSON object per line,
shown expanded here:

```json
{"schema": 4,
 "ts": "2026-11-26T09:14:03+01:00",
 "author": "<git config user.name>",
 "project": "<repo directory name>",
 "skill_version": "<metadata.version from this skill's SKILL.md>",
 "metrics_version": "<\"version\" from the metrics JSON, or null>",
 "model": "<model the candidates ran on>",
 "feature": {"slug": "search-filters", "summary": "<one line: what the user can now do>",
             "spec_ref": "SPEC.md#search-filters", "origin": "planned"},
 "base": {"commit": "<main sha at branch time>",
          "abs": {"loc": 0, "max_cc": 0, "high_cc_fns": 0, "erosion": 0, "verbosity": 0, "clone_ratio": 0, "lint_ratio": 0, "callables": 0, "test_loc": 0}},
 "n": 3,
 "candidates": [
   {"id": "a", "status": "DONE", "gates": "pass", "fix_rounds": 0,
    "abs": {"loc": 0, "max_cc": 0, "high_cc_fns": 0, "erosion": 0, "verbosity": 0, "clone_ratio": 0, "lint_ratio": 0, "callables": 0, "test_loc": 0},
    "delta": {"loc": 0, "max_cc": 0, "high_cc_fns": 0, "erosion": 0, "verbosity": 0, "clone_ratio": 0, "lint_ratio": 0, "callables": 0, "test_loc": 0},
    "tokens": 0, "duration_s": 0, "commit": "<sha>"},
   {"id": "c", "status": "DONE", "gates": "fail:regression", "fix_rounds": 0,
    "tokens": 0, "duration_s": 0, "commit": "<sha>"}],
 "recommended": "a", "picked": "a", "reason": "<one line>",
 "outcome": "merge"}
```

| Field | Where it comes from |
|---|---|
| `ts` | `date -Iseconds` when the record is written, with the time-zone offset |
| `author`, `project` | `git config user.name`; the repo's top-level directory name |
| `skill_version` | `metadata.version` in the frontmatter of this skill's `SKILL.md` |
| `metrics_version` | the `version` key of the metrics output. Records with different versions are not comparable. |
| `n` | N, the number of candidates built |
| `feature.origin` | `planned`, `added` or `change`, from `brainstorm.md` |
| `base.abs` | the metrics run on `feat/<slug>` |
| `abs`, `delta` | `abs`: every numeric key of the candidate's metrics JSON (all but `version`). `delta`: `abs − base.abs` for each key present in both; a key missing from either side, such as `verbosity_local`, is left out, not set to null. Only for candidates that passed stage 1 |
| `gates` | `pass`, or `fail:` followed by `gate-edited`, `format`, `check`, `lint`, `regression` or `acceptance` |
| `fix_rounds` | the number of fix rounds the candidate got (see Fix round) |
| `tokens`, `duration_s` | `.keel/scratch/<slug>/cost.json`, or `null` if the harness didn't report them |
| `picked` | the user's choice, or `null` if the feature was abandoned |
| `outcome` | `merge`, `pr` or `abandoned` |

Use `null` for anything unknown. Never invent a value. Records are only ever appended,
never edited. The file is git-ignored, and collaborators merge their logs outside the
repo. A record is identified by `ts`, `author` and `feature.slug` together.
