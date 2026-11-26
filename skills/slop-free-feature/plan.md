# Write the plan

Adapted from superpowers `writing-plans`. Write **one** plan that all N candidates
implement. It fixes what the user decided and the interfaces other code relies on. It
**leaves internal structure open**, because the candidates should differ in how they write
the code, and those differences are what the metrics rank.

Save it to `.slop/scratch/<slug>/plan.md`. Never commit it.

## Template

```markdown
# <Feature> plan

**Goal:** <one sentence>
**Approach:** <the approach the user picked, 2–3 sentences, and why the others were dropped>
**Spec:** <path#section>, origin: <planned | added | change>

## Constraints
<Requirements from the spec that apply to this feature (versions, dependencies, naming,
platform), one line each, values copied verbatim.>

## Interfaces
<Only what other code or the gate relies on: public functions, types, CLI flags, file
formats, with exact names and signatures. Say which module owns each.>

## Module boundaries
<Which modules or files the feature creates or changes, and what each is responsible for.
Split by responsibility. Name where the planned future features from the spec will plug in,
without building them.>

## Acceptance gate
<Copied from the conversation: the end-to-end test (path, scenario, expected output, command),
the extra verification steps, and the error-case tests. The test goes where the contract's
test command runs it.>

## Review focus
<Up to five inputs or failure modes the spec implies but the gate does not exercise, most
likely first, one line each with the behaviour a user would expect. Every implementer must
add a test for each.>

## Left to the implementer
<One line: internal structure, helpers, naming of non-public code.>
```

## Self-review before showing it

1. **Coverage:** every requirement from the conversation maps to the interfaces, the gate or
   the review focus.
2. **Consistency:** the names and types match everywhere they appear.
3. **Altitude:** the plan contains no function bodies and no step-by-step tasks. A plan
   that spells out the code makes all N candidates identical. Lines that decide nothing,
   such as "handle edge cases" or "add validation", are the opposite failure.
4. **Proportion:** the plan should be shorter than the code it describes.

Then show the user the plan. **Hard gate:** nothing is built until they approve it.
