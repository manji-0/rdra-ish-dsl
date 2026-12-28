# Refute the Findings

A reviewer who checks its own finding repeats the assumption behind it. Here a second agent,
which has not seen the review, tries to prove each finding wrong by running the model. It costs
about a second review, so it runs only in the cases that step 7 of `../SKILL.md` names.

## Choose the findings

Send each High and Medium finding marked `(review)`. A finding that a command printed already has
its evidence: send it only when the finding claims more than the diagnostic says, such as which
requirement it breaks. Leave out Low findings and questions. With nothing to send, say so and stop.

## Start the second agent

Start one fresh subagent for all of the findings, not a fork or a continuation of the review. Give it:

- the model's directory, and the base revision when the review is of a change;
- the requirement or request the review judged against, word for word;
- each finding's number, `<file>:<line>`, and claim. Leave out your reasons, the severity, and how
  sure you are;
- the instructions under [What the second agent does](#what-the-second-agent-does), or the path of
  this file.

If you cannot start a subagent, do not play its part. Report the findings as not refuted, and offer
to run this step in a new session.

## What the second agent does

Try to prove each finding wrong. Work on a copy of the model in a scratch directory, and never edit
the model itself. Run `rdra-ish check` on the copy first, so that you know what it prints unchanged.

| The finding claims | Try |
|---|---|
| A declaration, performer, grant, or effect is missing | Find it in another file, through `performs(Actor, Buc)`, or in `rdra-ish list` with `--kind usecase`, `effect`, `transition`, or `condition` |
| A wrong state can be reached | Add a `forbidden` or `invariant` that rules the state out, and run `rdra-ish verify` |
| A wrong step can happen, such as leaving an end state | Read the source states of the `transitions`, or add a `property` with `stable(...)`, and run `rdra-ish verify` |
| A state cannot be reached, or a use case never runs | Read `rdra-ish states` and the `Witness_*` and `Runs_*` lines of `check` |
| A rule does not catch a mistake | Put the mistake in the copy and run `check` or `verify`: an error that names the rule refutes the finding |
| The model contradicts the requirement | Quote the sentence of the requirement. A sentence with one meaning, which the model meets, refutes the finding; one that is too vague to test leaves it undecided |

When you add a check to the copy:

- A rule reads a key that `relate` generates only after the entity declares the column and the
  relate adopts it with `.key(...)`. Make that edit in the copy.
- `verify` runs at two instances per entity, not at the `[check]` instances of `rdra.toml`. Pass
  those with `--instances`.
- Read the line of the check you added, not the exit code: other findings can fail the run. A
  counterexample there confirms the finding. A pass refutes it within the printed `bounds:`, unless
  a `Vacuous_*`, `Witness_*`, or `Runs_*` line says that what the check is about never happens.
- Before you count a pass, put the mistake the finding describes in the copy and see the check
  fail. A check that cannot fail refutes nothing.

Give each finding one verdict, with the command you ran and the lines it printed:

- **Refuted**: a run, or a declaration at `<file>:<line>`, contradicts the claim.
- **Confirmed**: a run shows what the finding claims, or you looked where the claim would fail
  and it holds. Say where you looked.
- **Undecided**: no run settles it, the run stopped at a cap, or it lists the check you added under
  `not checked:`. Being unable to refute a finding does not confirm it.

Split a claim that is right in part, such as a fact and the judgment drawn from it, and give each
half its verdict. Report no new findings, except an error that `check` prints and no finding names.

## Use the verdicts

1. Run one command of each refutation yourself before you drop the finding: the second agent can be
   wrong too. If the result differs, the finding is undecided.
2. Drop the refuted findings from `## Findings`. Keep the confirmed ones, with the command that
   showed each as the source. Turn an undecided one into a question, or keep it marked
   `(review, undecided)`.
3. Add the section `## Refutation` to the report, as `output-format.md` shows it, so that the reader
   sees what was dropped and why.
