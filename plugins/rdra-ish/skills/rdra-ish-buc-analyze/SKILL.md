---
name: rdra-ish-buc-analyze
description: >-
  Answer one question about an RDRA-ish model or BUC: its refinement stage, what is
  missing, who may do what, which system owns an API, which states are reachable, or
  what a screen offers in each state. Use when the user asks such a question, or what a
  finding of rdra-ish check, states, or next means (Witness_*, Deadlock_*, Runs_*,
  Vacuous_*, MemoryCapReached). For a verdict on a whole model or a change, use
  rdra-ish-review; for temporal properties and rules that need two rows,
  rdra-ish-verify.
license: MIT
---

## Steps

1. Run `rdra-ish check <src-dir>/` first, unless the user only asks what a command does.
   Paste the `bounds:` line and the last line exactly as printed.
2. Load the question's reference from the table below, and run only its commands.
3. Judge each gap at the model's stage. Screens and data touchpoints are business-facing.
   The API boundary, entity structure, lifecycle, and rules are technical commitments.
4. Report with `../rdra-ish-review/references/output-format.md`: each finding with the
   command and diagnostic behind it, the `bounds:` line, and everything under
   `not checked:` as not checked.
5. End with the next refinement question or the smallest model change.

| The question | Load |
|---|---|
| Where are we in refinement? What should we ask next? | `references/stage-readiness.md` |
| What is missing in this BUC or model? | `references/coverage-gaps.md` |
| Are permissions and media right? | `references/access-permissions.md` |
| Are API and system boundaries sound? | `references/api-system-boundaries.md` |
| Which states are reachable? What do `Witness_*`, `Deadlock_*`, `Runs_*` mean? | `references/state-patterns.md` |
| What can a user see and do on a screen, and why is an action blocked there? | `references/state-patterns.md` (`states --screen <ScreenId>`) |
| Do temporal properties or two-row rules hold? | skill `rdra-ish-verify` |
