# Understand the feature

Adapted from superpowers `brainstorming`. The goal is to find out what the user actually
wants, and why, before anything is built. The user should end up making the decisions only
they can make, and you make the rest out loud.

## Look before you ask

Read the spec, the feature's entry in it, and the code the feature would touch. Keep
reading until you can explain how the relevant parts work today and what this change would
touch. Never ask what the spec or the code already answers. Never reopen what the spec
already decides.

## Is it in the spec?

Classify the feature's origin, because the log records it:

- **planned:** the spec already describes the feature. Its section is the `spec_ref`.
- **added:** the feature is new and the spec doesn't mention it.
- **change:** the feature alters how something the spec already describes behaves.

For **added** and **change**, say so in your first message. Say whether it conflicts with,
or reshapes, anything else in the spec, including the planned features. Before you lay out
the approaches, draft the new or changed spec entry with the user: a few lines in the
spec's own style, which the user approves. The spec stays the single source of truth.
Step 3 commits the entry, and the entry becomes the `spec_ref`.

## First message (about 200 words)

- Echo the feature back in your own words: what it does, who it's for, and why, as far as
  the user has said.
- Say what you found: the parts it touches, and any constraint, conflict or cheaper path
  they may not have considered.
- End with one line inviting corrections. If they haven't said *why* they want the feature,
  ask that as one open question with nothing to pick from.

## The conversation

- Ask a question only when the answer would change what gets built and nothing already
  answers it. Ask one at a time, and build each question on their last answer.
- Otherwise state your call and your reason as a proposal they can correct.
- Cover goals, non-goals, and **anti-goals** (what would make this a failure even if it
  works).
- Cover **error and edge behaviour.** How should bad input, missing files and limits
  behave? This is where agent code breaks later, so get the user's answer, not your
  default.
- **Play it back** in 150–250 words as soon as you understand a part, then move on to the
  next.

## Lay out the approaches

Do this in a message of its own. Sketch 2–3 real ways to build the feature, grounded in the
existing code and the spec's planned features. For each, say what it trades off now and
what it costs later, when the next planned features arrive. Recommend one and say why. The
user picks, and that pick is the architecture all N candidates will share.

If the user can't choose between two architectures, offer a throwaway spike of each. Spikes
are never merged. What they teach comes back into this conversation.

## The acceptance gate (exit condition)

The user defines it. You help make it concrete:

- **End-to-end test:** the scenario, its inputs, the expected observable output, where the
  test file lives, and the command that runs it.
- **Verification gate:** anything beyond the test suite. Examples are a performance bound, a
  CLI smoke run, or a manual check the user will do.
- **Error cases:** at least one test for the error behaviour agreed above.

Step 1 is done when the user has picked an approach and agreed to the gate written out in
full. Then go to `plan.md`.
