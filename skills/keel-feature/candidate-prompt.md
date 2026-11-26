# Build candidates

Adapted from superpowers `dispatching-parallel-agents` and its implementer prompt.

## Set up

For each of the N candidates *x* (a, b, c, …):

```bash
git worktree add .worktrees/<slug>-x -b cand/<slug>-x feat/<slug>
```

## Dispatch

Send all N dispatches **in one message** so they run in parallel.

- Use **the same prompt and the same explicit model** for every candidate, so the only
  difference between them is the run itself. Default to the session's model.
- Subagents never inherit this session. Paste in everything they need.

```text
Agent (general-purpose), model: <same for all>
description: "Implement <slug> candidate <x>"
prompt: |
  You are implementing one feature in <project>. Other agents are implementing the same plan
  independently. You will not see their work, and they will not see yours.

  Work only in: <absolute path to .worktrees/<slug>-x>  (branch cand/<slug>-x)
  Your shell starts in another checkout of the same repo, so begin every command
  with `cd <absolute path to .worktrees/<slug>-x> && `. The one file you write
  outside the worktree is your report (see Report).

  ## Read first
  - The plan: <absolute path to .keel/scratch/<slug>/plan.md>
  - The spec section: <path and section>
  - CLAUDE.md in the repo. Follow its code rules.

  ## Fixed, do not change
  - The interfaces and module boundaries in the plan.
  - The acceptance gate files: <paths>. If you think the gate is wrong, stop and report
    NEEDS_CONTEXT. Do not edit it.

  ## How to work
  1. For each Review-focus item and each unit of behaviour you add, write the test first.
     Run it, and watch it fail for the reason you expect. Before you write a test, name the
     production change that would make it fail. Assert on real behaviour, not on mocks.
  2. Write the simplest code that makes it pass. Add nothing the plan doesn't ask for.
  3. Refactor while the tests are green: remove duplication, split any function that is
     taking over unrelated branches, and improve names.
  4. Repeat until the acceptance gate passes.
  5. Run all of these and read their output: <format command>, <check command>,
     <lint command>, <test command>, <gate command>.
  6. Commit to your branch. Do not merge, push or touch other branches.

  Do not spawn subagents. If the task needs an architecture decision the plan doesn't make,
  stop and report BLOCKED. Bad work is worse than no work.

  ## Report
  Write the details to <absolute path to .keel/scratch/<slug>/report-x.md>: what you built, the
  test evidence (the RED and GREEN commands with their output), the files changed, and your
  concerns.
  Reply in under 10 lines with:
  - Status: DONE | DONE_WITH_CONCERNS | BLOCKED | NEEDS_CONTEXT
  - Commits (short SHA and subject)
  - Gate result (one line)
  - Concerns
```

## When they return

Record each dispatch's token count and wall-clock duration, if the harness reports them,
in `.keel/scratch/<slug>/cost.json`. The log needs them.

Don't trust the reports. Evaluation re-runs everything, so go to `evaluate.md`.

If a candidate reports BLOCKED or NEEDS_CONTEXT, tell the user. The answer usually belongs
in the plan. If the plan changes, every candidate restarts from the new plan, so the
comparison stays fair.
