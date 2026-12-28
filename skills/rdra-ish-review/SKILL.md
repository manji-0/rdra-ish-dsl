---
name: rdra-ish-review
description: >-
  Review an RDRA-ish model, or a change to .rdra files, and give a verdict: findings
  with severity, source, and fix over every area (traceability, access, APIs, data,
  lifecycle, rules). Use when the user asks to review or audit a model, or a pull
  request that touches .rdra files. For one narrow question, such as a BUC's stage or
  who may call an API, use rdra-ish-buc-analyze.
license: MIT
---

## Steps

1. Run `rdra-ish check <src-dir>/`. A load or type error (`error: path:line:col: ...`)
   means nothing was explored: report it and stop there, since the later steps need a model
   that loads. Edit the model only when the user asked for fixes. A lifecycle finding
   prints its name: `error[<Name>]` or `warning[<Name>]`. Paste the `bounds:` line and the
   last line exactly as printed. For a change, run `check` and `lint` on the base revision
   too, and report what the change adds apart from what was already there.
2. Run `rdra-ish lint <src-dir>/ --format table` for review readiness.
3. Find the stage with `rdra-ish next <src-dir>/`. Report a gap the next stage fills as a
   question, not a defect; early stages protect business intent, later ones check
   boundaries, data, lifecycle, and rules.
4. Walk `references/checklist.md`, area by area.
5. When the change claims a contract, run its export, `rdra-ish verify` for properties and
   two-row rules, and `rdra-ish check --code` when the model has a `[code.<lang>]` table.
6. Write the findings in the shape of `references/output-format.md`. Mark each finding
   with the command and diagnostic that printed it, or `(review)` when you concluded it
   yourself.
7. Have a second agent try to refute the `(review)` findings, as `references/refute.md` says,
   when the user asks for it, or when a wrong rule in the reviewed part would cost money,
   open access, or expose or lose personal data. It costs about a second review, so skip it
   for any other model, and do not offer it for a review without `(review)` findings.

## References

- `references/checklist.md`: what to look for in each area, with links to the analysis
  references that explain each diagnostic.
- `references/output-format.md`: the template, severities, and evidence rules.
- `references/refute.md`: which findings to have refuted, what the second agent gets and
  runs, and how its verdicts change the report.
- `../rdra-ish-write/references/syntax.md`: predicate signatures.
