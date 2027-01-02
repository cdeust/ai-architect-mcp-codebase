# ADR-0072: an answer carries a measured probability, and never the word exact

- **Status:** accepted
- **Date:** 2027-01-01
- **Supersedes:** the label `exact` of ADR-0064, ADR-0067 and ADR-0068. Their rules stay.

## Context

`get_impact` and `detect_changes` labelled an answer `exact` or `lower-bound`. `exact` meant that the server saw nothing
that could hide a caller. It was read as a promise that the list is complete, and no program can make that promise.

Rice's theorem says that every non-trivial property of what a program computes is undecidable: no algorithm answers it
for all programs (H. G. Rice, "Classes of Recursively Enumerable Sets and Their Decision Problems", *Transactions of the
American Mathematical Society* 74 (1953), 358-366, [doi:10.1090/S0002-9947-1953-0053041-6](https://doi.org/10.1090/S0002-9947-1953-0053041-6)).
"Nothing else calls this function when the program runs" is such a property. A tool that errs on no side does not exist;
what a tool can have is a known rate of errors.

The theorem gives no number. It says that certainty is out of reach, and a probability has to come from a measure.

## Decision

**Modification.**

1. The label `exact` is now `no-known-gap`, and `callers_completeness` says `no_known_gap`. The word says what the server
   knows: it read nothing that hides a caller. `lower-bound` keeps its name, its rules and its reasons. The rules that
   choose between the two are the same and are still proved (`rattle/graph_boundary`).
2. `get_impact` carries `completeness_probability`. Where a compiler judged answers of that language and that label,
   `value` is the share that it found right. An answer is right when its list holds each method that the compiler shows
   calling the target, and none that does not call it. `at_least_95` is the lower bound of this share at 95 %, and
   `right`, `judged`, `projects`, `judge` and `measured_on` say where it comes from.
3. Where no compiler judged such answers, `value` is null and `reason` says why. This holds for each language but Java,
   for a target that is no method, for a graph that an older release resolved, and with sibling graphs.
4. The numbers are in `src/measured_rates.tsv`, and a row is written only from a run over public projects that served no
   rule. `docs/evaluation.md` describes the run.

**Reason.** A reader who decides whether to delete a function needs to know how often such an answer is wrong. A word
cannot say it, and the one in place said the opposite of what is provable.

**Result.** For Java, over public repositories that served no rule:

| Label | Answers | Wrong | Share that was right | At least, at 95 % | Repositories |
|---|---:|---:|---:|---:|---:|
| `no-known-gap` | 90,006 | 67 | 0.9992 | 0.9971 | 262 |
| `lower-bound` | 63,652 | 2,030 | 0.9681 | 0.9590 | 268 |

A `lower-bound` is wrong forty times as often: the label tells two kinds of answers apart, and the reasons of the second
say where to look. No other language has a row yet.

## What the number is not

- It is a frequency over the answers of one kind, and not a computation about the one symbol asked for. Two answers with
  one label carry one number.
- It speaks of the calls that the compiler writes. A call by reflection or by a framework is in no bytecode, so the
  judge does not count it as missing.
- The projects were drawn from public repositories, and at most 1,000 methods were asked about in each. A private code
  base can differ. The errors of one project go together, so `at_least_95` is computed with a correlation of 0.19
  between the answers of one project, which was fixed before the measure. This is why it is wider than a bound that
  takes each answer for itself. For `lower-bound` the repositories are resampled instead.
- The run on these projects is a second one: an earlier version of the program had been run on them, and no rule was
  chosen from it.

## Alternatives

- **Keep `exact` and add the number.** The word would still promise what the number denies.
- **A number for each answer, computed from the confidences of its edges.** The confidences are policy values and no
  measure says that they are calibrated, so their product would look like a probability without being one.
- **One number for all languages.** Java is the only one that a compiler judged over hundreds of projects.

## Consequences

- A client that compares `epistemic` with `exact` must compare it with `no-known-gap`. The change is breaking and the
  changelog says so.
- A new language comes without a number until its compiler has judged it on projects that served no rule.
- A change of the rules of a language makes its row old: the run is repeated before a release that changes them.
