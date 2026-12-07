---
title: How accurate is the reference check
description: How Overfull's reference check is measured against real and fabricated bibliography entries, what the numbers mean, and what the check cannot do.
order: 53
section: Project
---

The table under "Measured" comes from `bench/refs/results.json`, the latest
monthly run committed to the repository. `README.md` and the home page show two of
its numbers from the same file.

## Method

The benchmark lives in `bench/refs/`. It checks two BibTeX files with the same
code `overfull check` uses, against the live indexes:

- **Real entries** (124): works found through the indexes' own listings and
  fetched with Overfull's lookup, never written by hand. Journal articles,
  proceedings papers, preprints, books, a dissertation and titles in other
  languages, across several fields.
- **Fabricated entries** (90), derived mechanically from the real ones, 30 per
  class: invented titles with no identifier, real titles with wrong authors and
  year, and real entries carrying the DOI of a different work.

[The dataset notes](https://github.com/amet13/overfull/blob/main/bench/refs/dataset/README.md)
say how every entry was obtained.

## What is reported

- **False "not found" on real works.** The share of real entries the check
  reports as `reference-not-found`. This is the number that matters most: a
  check that cries wolf teaches people to ignore it.
- **Detection per fabricated class.** The share reported as not found, as a
  metadata mismatch, or as a DOI that belongs to another work.
- **Undecided.** Entries the check could not decide, because no index answered
  or the kind of entry is not indexed.
- **Time** per entry (median and 95th percentile) and in total, and which
  indexes were reachable during the run.
- **By lookup path.** The real-work rates and the detection again, split
  between entries with a DOI or other identifier (looked up directly) and
  entries looked up by title only. In the 2026-12-04 run every real miss was
  title-only: 2 of 40 not found and 5 of 40 undecided, against 0 of 84 with an
  identifier. Adding the DOI or arXiv id is the most effective fix.
- **`reference-ambiguous` warnings** per class: entries whose title an index
  knows from other works. They are counted apart from detection, which counts
  only `reference-not-found`, mismatches and wrong DOIs.

Each number comes with its count and a 95% confidence interval. A run is
**partial**, and never published, when it used `--limit` or when an index
failed every request it got (the dblp search API does not count when dblp's
SPARQL endpoint answered): it did not measure what that index adds.

## Run it yourself

```bash
node bench/refs/run.mjs
```

It writes `bench/refs/results.json` and prints the table. A GitHub workflow
(the bench task of `.github/workflows/maintenance.yml`) runs it monthly and on demand,
and opens a pull request with the new numbers. When an index timed out so often
during the run that it was switched off, the entries it alone could settle end as
"lookup incomplete", and the run measures the outage rather than the check: that
pull request waits for a person instead of merging itself.

## On the build-log rules

The reference check is one part of Overfull. The build-log rules (undefined
commands, missing files, overfull boxes, stale references and the rest) have their
own measurement, `bench/rules/`. Each case in `corpus/` is a small LaTeX project
that fails in one known way, with the log of a real TeX Live run committed next to
it. The benchmark runs the rules on those logs and counts, per rule, whether the
expected rule is raised (recall) and whether the rules raised on a case were the
expected ones (precision). It needs no Docker and no network, and CI fails when the
table below is out of date.

Read the numbers for what they are. The rules were written against these cases, so
the table shows that no rule has regressed and which rules have no case yet. It
does not say how often a rule is right on your own document: that needs logs from
real papers, which the corpus does not have yet. It holds one clean document, so
the false-alarm figure is weak evidence. Cases from real build failures are
welcome as issues.

<!-- rules:start (written by bench/rules/run.mjs --write) -->

Build-log rules on the 55 cases of `corpus/`:

| Measure | Value | Count |
|---|---:|---:|
| Cases where the rules raised exactly the expected set | 100.0% (95% CI 93.5–100.0%) | 55/55 |
| Recall (expected rule raised) | 100.0% (95% CI 93.8–100.0%) | 58/58 |
| Precision (raised rule was expected) | 100.0% (95% CI 93.8–100.0%) | 58/58 |
| Clean documents with a false alarm | 0/1 | |
| Rules with a corpus case | 95.6% | 43/45 |

No corpus case yet: `tex-error`, `font-feature-missing`.

| Rule | Expected | Raised | Recall | Precision |
|---|---:|---:|---:|---:|
| `biblatex-error` | 1 | 1 | 100.0% | 100.0% |
| `bibliography-missing` | 1 | 1 | 100.0% | 100.0% |
| `bibliography-stale` | 1 | 1 | 100.0% | 100.0% |
| `command-already-defined` | 1 | 1 | 100.0% | 100.0% |
| `dimension-too-large` | 1 | 1 | 100.0% | 100.0% |
| `double-script` | 1 | 1 | 100.0% | 100.0% |
| `duplicate-label` | 1 | 1 | 100.0% | 100.0% |
| `empty-bibliography` | 1 | 1 | 100.0% | 100.0% |
| `environment-mismatch` | 1 | 1 | 100.0% | 100.0% |
| `environment-undefined` | 2 | 2 | 100.0% | 100.0% |
| `extra-brace` | 2 | 2 | 100.0% | 100.0% |
| `float-too-large` | 1 | 1 | 100.0% | 100.0% |
| `font-not-found` | 1 | 1 | 100.0% | 100.0% |
| `font-substitution` | 1 | 1 | 100.0% | 100.0% |
| `hyperref-error` | 1 | 1 | 100.0% | 100.0% |
| `illegal-parameter-number` | 1 | 1 | 100.0% | 100.0% |
| `lonely-item` | 1 | 1 | 100.0% | 100.0% |
| `misplaced-alignment-tab` | 1 | 1 | 100.0% | 100.0% |
| `missing-begin-document` | 1 | 1 | 100.0% | 100.0% |
| `missing-brace` | 1 | 1 | 100.0% | 100.0% |
| `missing-dollar` | 6 | 6 | 100.0% | 100.0% |
| `missing-figure` | 1 | 1 | 100.0% | 100.0% |
| `missing-file` | 1 | 1 | 100.0% | 100.0% |
| `missing-glyph` | 1 | 1 | 100.0% | 100.0% |
| `missing-item` | 1 | 1 | 100.0% | 100.0% |
| `missing-package` | 1 | 1 | 100.0% | 100.0% |
| `no-line-to-end` | 1 | 1 | 100.0% | 100.0% |
| `not-in-outer-par-mode` | 1 | 1 | 100.0% | 100.0% |
| `option-clash` | 1 | 1 | 100.0% | 100.0% |
| `overfull-box` | 1 | 1 | 100.0% | 100.0% |
| `pdf-string-token` | 1 | 1 | 100.0% | 100.0% |
| `preamble-only` | 1 | 1 | 100.0% | 100.0% |
| `rerun-needed` | 1 | 1 | 100.0% | 100.0% |
| `runaway-argument` | 1 | 1 | 100.0% | 100.0% |
| `tex-capacity-exceeded` | 1 | 1 | 100.0% | 100.0% |
| `tikz-error` | 1 | 1 | 100.0% | 100.0% |
| `undefined-citation` | 2 | 2 | 100.0% | 100.0% |
| `undefined-color` | 1 | 1 | 100.0% | 100.0% |
| `undefined-control-sequence` | 7 | 7 | 100.0% | 100.0% |
| `undefined-reference` | 2 | 2 | 100.0% | 100.0% |
| `unicode-character` | 1 | 1 | 100.0% | 100.0% |
| `unknown-graphics-extension` | 1 | 1 | 100.0% | 100.0% |
| `unknown-package-option` | 1 | 1 | 100.0% | 100.0% |

<!-- rules:end -->

Run it: `node bench/rules/run.mjs`.

## On HALLMARK, the public benchmark

[HALLMARK](https://github.com/rpatrik96/hallmark) (MIT licence) is a public
benchmark of citation hallucination detection, built by others: BibTeX entries
labelled valid or hallucinated, with 14 kinds of hallucination in three tiers of
difficulty. Overfull is run on its `dev_public` split (v1.2, at a pinned commit:
501 valid and 618 hallucinated entries) with the same verification
`overfull check` uses, against the live indexes, monthly with the benchmark above.

A run is partial, and not published, when it used `--limit` or when an index left
more than 1% of the entries without an answer: its requests for them failed, or were
skipped after the check took the index out for the rest of the run. An index that is
down, from the start or from halfway, does that. Fewer is published, and the table
names the index and how many entries it left: usually Semantic Scholar's rate limit
without an API key, on the one or two entries that reach that fallback search.

An entry counts as flagged when the check gives it an error or a warning that says
the entry is wrong: not found, a DOI or arXiv id of another work, metadata that
differs from the record, or a title that an index knows only from other authors
(`reference-ambiguous`). An entry the check could not decide (no index answered,
or not indexed) counts as valid, as HALLMARK scores an undecided answer.

<!-- hallmark:start (written by bench/hallmark/docs.mjs) -->

Overfull 4.1.0 on HALLMARK v1.2 `dev_public` (501 valid, 618 hallucinated entries), 2026-12-05; api.crossref.org did not answer for 1 entry, doi.org did not answer for 5 entries, export.arxiv.org did not answer for 2 entries, api.semanticscholar.org did not answer for 1 entry.

| Measure | Overfull | Count | Target |
|---|---:|---:|---:|
| Detection, all hallucinated entries | 68.8% (95% CI 65.0–72.3%) | 425/618 | |
| Detection, Tier 1 (easy) | 73.0% | 108/148 | ≥ 95% |
| Detection, Tier 2 (medium) | 58.8% | 171/291 | ≥ 70% |
| Detection, Tier 3 (hard) | 81.6% | 146/179 | |
| Valid entries flagged (false positives) | 0.0% (95% CI 0.0–0.8%) | 0/501 | ≤ 3% |
| Valid entries left undecided | 0.0% | 0/501 | |
| F1 | 0.815 | | |

| Hallucination type | Tier | Detected | Count |
|---|---:|---:|---:|
| `fabricated_doi` | 1 | 100.0% | 38/38 |
| `future_date` | 1 | 100.0% | 30/30 |
| `nonexistent_venue` | 1 | 0.0% | 0/39 |
| `placeholder_authors` | 1 | 97.6% | 40/41 |
| `chimeric_title` | 2 | 100.0% | 47/47 |
| `hybrid_fabrication` | 2 | 100.0% | 31/31 |
| `merged_citation` | 2 | 96.7% | 29/30 |
| `partial_author_list` | 2 | 6.3% | 2/32 |
| `preprint_as_published` | 2 | 0.0% | 0/31 |
| `swapped_authors` | 2 | 76.1% | 54/71 |
| `wrong_venue` | 2 | 16.3% | 8/49 |
| `arxiv_version_mismatch` | 3 | 53.1% | 26/49 |
| `near_miss_title` | 3 | 80.8% | 42/52 |
| `plausible_fabrication` | 3 | 100.0% | 78/78 |

<!-- hallmark:end -->

What the table shows:

- **Invented works are caught.** Fabricated DOIs, future dates, placeholder
  authors, chimeric and merged titles, and plausible-sounding papers that do not
  exist are flagged almost always: no index has them, or the DOI or arXiv id names
  another work.
- **The venue is not checked.** An entry is matched on its title, authors, year
  and identifiers; `booktitle` and `journal` are not compared with the record. A
  real paper with an invented venue, the wrong venue, or a preprint presented as a
  conference paper passes. This is most of what Tier 1 and Tier 2 miss.
- **A shortened author list passes.** Entries routinely cut long author lists, so
  missing authors are not reported. A wrong first author, or authors swapped in
  from another paper, usually are.
- **Valid entries are rarely flagged.** The false positives found on the first
  run (arXiv papers retitled after the cited version, titles with math) were
  fixed before these numbers.

```bash
node bench/hallmark/run.mjs      # writes bench/hallmark/results.json
node bench/hallmark/docs.mjs     # puts its table on this page
```

`node bench/hallmark/predictions.mjs > predictions.jsonl` prints the answers in
HALLMARK's format, so `hallmark evaluate --predictions predictions.jsonl --split
dev_public` scores them with HALLMARK's own tool and compares them with the tools
on its leaderboard. Overfull's confidence values are fixed per answer, not
calibrated.

## What the check cannot do

- It does not judge whether a cited work supports the sentence that cites it.
- Index coverage is incomplete. Theses, workshop papers, technical reports,
  books from small publishers and very recent work are often missing. Such
  entries are reported as "could not be checked", never as invented.
- A "not found" is a prompt to look at the entry, not proof that the work does
  not exist.
