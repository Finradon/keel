---
name: keel-feature
description: Implements one feature of a Rust project end to end in a workflow built to resist code-quality decay. The user defines the feature and its end-to-end gate, one design-level plan is written, the gate is written first, N independent implementations (3 by default) are built in worktrees, gates filter them, metrics rank them, and the user picks the winner. Use only when the user invokes it.
argument-hint: "[n=<candidates>] <feature>"
disable-model-invocation: true
metadata:
  version: "0.1.0"
---

# Keel feature

One feature, one fresh session, one merged branch.

**Rust only.** The gates, the lint check and `keel-metrics` assume a cargo project.

**N** is the number of candidates: `n=<k>` in the invocation (k ≥ 2), otherwise 3. The
candidates are named a, b, c, … in order.

Why this shape:

- **Regressions are the main measurable cost** of building on agent-written code, so the
  accumulated test suite stays green at every step, and the feature's own gate is written
  before any code.
- **The architecture is a human decision.** The user picks the approach and approves the
  plan. Metrics can't see whether a design is extensible.
- **Quality problems in how the code is written vary between runs, and metrics catch
  them.** So the same plan is built N times, and gates filter the candidates before
  metrics rank them.

## Before you start

Stop and tell the user if any of these is not true:

1. **The session is fresh.** If this conversation already holds other work, ask the user to
   start a new session and invoke the skill again.
2. **The project contract exists.** It's the "Project contract" section of `CLAUDE.md` or
   `AGENTS.md` (format, check, lint, test and metrics commands, plus the spec and docs paths). Name
   whatever is missing.
3. **`main` is clean and green.** The working tree is clean, and the format check, check,
   lint and test commands all pass on `main`. If `main` is red, fixing it comes first.
   That is a separate task, not this skill.
4. **`.gitignore` on `main` lists `.worktrees/` and `.keel/`.** Step 2 already writes to
   `.keel/`. If either is missing, ask the user, then add them and commit that on `main`
   before you go on.

Then read the spec and `CLAUDE.md` or `AGENTS.md`, and read the code the feature will touch.

## Workflow

Create one todo per step.

1. **Understand the feature.** Follow `brainstorm.md`.
   - It classifies the feature's origin as `planned`, `added` or `change`.
   - It drafts the spec entry if the spec doesn't cover the feature yet.
   - It ends when the user has picked an approach and defined the acceptance gate.
2. **Plan.** Write one plan with `plan.md` and save it to
   `.keel/scratch/<slug>/plan.md`. **Hard gate:** nothing gets built until the user approves
   the plan.
3. **Gate first.**
   - Note `main`'s commit, because the log needs it.
   - Create branch `feat/<slug>` from `main` and switch the main checkout to it:
     `git switch -c feat/<slug> main`. The gate commit, the candidates' base and the
     fast-forward in Finish all happen on this branch, in the main checkout.
   - If brainstorming produced a new or changed spec entry, write it into the spec.
   - Write the end-to-end test and any gate scripts exactly as the plan defines them.
   - Put the end-to-end test where the contract's test command runs it, for example
     `tests/e2e_<slug>.rs`. That way it joins the regression suite for every later feature.
   - Run the gate. It must fail, and fail because the feature is missing, not because of a
     typo or a setup error.
   - Show the user the test and the failing output. The test is the contract, so the user
     approves it.
   - Commit the spec entry and the gate together as
     `test(<slug>): add spec entry and acceptance gate`. Every candidate starts from this
     commit.
4. **Build candidates.** Follow `candidate-prompt.md`.
5. **Evaluate.** Follow `evaluate.md`. The user picks the winner.
6. **Finish.** See below.

## Finish

1. Fast-forward `feat/<slug>` to the winner: `git merge --ff-only cand/<slug>-x`.
2. List this feature's candidate worktrees (`.worktrees/<slug>-*`) and `cand/<slug>-*`
   branches by name, then remove all of them. The winner's commits are already on
   `feat/<slug>`. Never remove anything else.
3. On `feat/<slug>`, run every contract command plus the gate, and show the output.
4. Document the feature:
   - Mark its spec entry as implemented, and record any deviation from the spec. For an
     `added` or `change` feature, that is the entry written in step 3.
   - Add or update the user-facing docs at the contract's docs path. Write what a user needs,
     not how the code was built.
   - Commit.
5. Ask the user whether to merge into `main` locally or open a PR.
6. Append the log record to `.keel/log.jsonl` in the main checkout (schema in
   `evaluate.md`). It is git-ignored; don't commit it.
7. Merge, or open the PR, as the user chose. After a local merge, run the test command on
   `main` again.
8. Delete `.keel/scratch/<slug>/`. Keep `.keel/log.jsonl`. Tell the user the feature is done, and that the next
   feature starts in a fresh session.

**If the feature is abandoned** at any point after step 3, still write the log record, with
`"outcome": "abandoned"`. Failures are data too.

## Rules

- **Evidence before claims.** Before you say something passes, run the command in this
  step, read the exit code and the output, and quote it. A subagent reporting "DONE" is a
  claim. Its branch, its diff and your own re-run are the evidence.
- **The gate is fixed once committed.** Only the user can approve changes to the gate files
  after step 3. A candidate that edits them is disqualified.
- **Scratch stays out of git.** Plans, reports and metric dumps live in
  `.keel/`, which is git-ignored. The repo only gains the feature's code, its tests and
  its docs.
- **Ask one question at a time, in plain language.** When you can make a reasonable call
  yourself, state the call and why, and let the user correct it.

---
Parts of this skill are adapted from obra/superpowers (MIT; © 2025 Jesse Vincent). See
`NOTICE.md` at the repository root.
