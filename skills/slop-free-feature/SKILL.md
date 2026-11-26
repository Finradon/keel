---
name: slop-free-feature
description: Implements one feature end to end in a workflow built to resist code-quality decay. The user defines the feature and its end-to-end gate, one design-level plan is written, the gate is written first, N independent implementations are built in worktrees, gates filter them, metrics rank them, and the user picks the winner. Use only when the user invokes it.
disable-model-invocation: true
---

# Slop-free feature

One feature, one fresh session, one merged branch.

Why this shape:

- **Regressions are the main measurable cost** of building on agent-written code, so the
  accumulated test suite stays green at every step, and the feature's own gate is written
  before any code.
- **The architecture is a human decision.** The user picks the approach and approves the
  plan. Metrics can't see whether a design is extensible.
- **Slop in how the code is written varies between runs, and metrics catch it.** So the same
  plan is built N times, and gates filter the candidates before metrics rank them.

## Before you start

Stop and tell the user if any of these is not true:

1. **The session is fresh.** If this conversation already holds other work, ask the user to
   start a new session and invoke the skill again.
2. **The project contract exists.** It's the "Project contract" section of `CLAUDE.md`
   (format, check, lint, test and metrics commands, plus the spec and docs paths). Name
   whatever is missing. The metrics command is the only optional entry (see
   `evaluate.md`).
3. **`main` is clean and green.** The working tree is clean, and the format check, check,
   lint and test commands all pass on `main`. If `main` is red, fixing it comes first.
   That is a separate task, not this skill.

Then read the spec and `CLAUDE.md`, and read the code the feature will touch.

**N** (the number of candidates) defaults to 3, and the user can change it. With N = 1, skip
the ranking and keep the gates.

## Workflow

Create one todo per step.

1. **Understand the feature.** Follow `brainstorm.md`.
   - It classifies the feature's origin as `planned`, `added` or `change`.
   - It drafts the spec entry if the spec doesn't cover the feature yet.
   - It ends when the user has picked an approach and defined the acceptance gate.
2. **Plan.** Write one plan with `plan.md` and save it to
   `.slop/scratch/<slug>/plan.md`. **Hard gate:** nothing gets built until the user approves
   the plan.
3. **Gate first.**
   - Note `main`'s commit, because the log needs it.
   - Create branch `feat/<slug>` from `main`.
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
6. Append the log record to `.slop/log.jsonl` in the main checkout (schema in
   `evaluate.md`). It is git-ignored; don't commit it.
7. Merge, or open the PR, as the user chose. After a local merge, run the test command on
   `main` again.
8. Delete `.slop/scratch/<slug>/`. Keep `.slop/log.jsonl`. Tell the user the feature is done, and that the next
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
  `.slop/`, which is git-ignored. The repo only gains the feature's code, its tests and
  its docs.
- **Ask one question at a time, in plain language.** When you can make a reasonable call
  yourself, state the call and why, and let the user correct it.

---
Parts of this skill are adapted from obra/superpowers (MIT; © 2025 Jesse Vincent). See
`NOTICE.md` at the repository root.
