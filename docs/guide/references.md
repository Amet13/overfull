---
title: References
description: How Overfull verifies bibliography entries against CrossRef, doi.org, arXiv, DBLP, OpenAlex, Semantic Scholar, Europe PMC and the ACL Anthology, what each service receives, the outcomes, false positives, opting out, configuration, offline use, and why it never calls a reference fake.
order: 31
section: Checks
---

Invented references are the most visible failure of AI-assisted writing, and
they also happen by hand: a wrong year copied from a blog, a title from memory,
a DOI with a typo. The `references` check looks up every cited entry in public
scholarly indexes.

## How it works

For each entry that your document cites (keys come from the `.aux` or `.bcf`; if
neither exists, every entry is checked):

1. If it has a DOI, resolve it through doi.org and CrossRef (DataCite DOIs for
   datasets and software resolve through doi.org too). TeX escapes in the field
   (`10.1007/978-3-030-58452-8\_13`) are read as the plain DOI. When doi.org
   cannot be reached, OpenAlex is asked for the record of that one DOI.
2. Else, if it has an arXiv id (`eprint` with `archivePrefix = {arXiv}`, or an
   arXiv URL), query the arXiv API. When arXiv may not be asked (the browser
   check), arXiv's DOI of the paper (`10.48550/arXiv.<id>`) is resolved through
   doi.org, which passes it to DataCite. When that or arXiv cannot answer,
   OpenAlex is asked for the same DOI.
3. Else, if it names an ACL Anthology id or URL (`2020.acl-main.1`,
   `aclanthology.org/P19-1001`), fetch the record from the ACL Anthology; if it
   has a PubMed or PubMed Central id (`pmid`, `pmcid`, or a PubMed URL), fetch it
   from Europe PMC.
4. Else, search by title: CrossRef first, then DBLP when CrossRef did not find
   the work, then arXiv (and OpenAlex when the `OPENALEX_API_KEY` environment
   variable is set). When none
   of them finds the work, Semantic Scholar and then Europe PMC are asked, one at
   a time, and at most three title searches answer for one entry. When DBLP
   gives no answer (it often refuses automated requests) and no OpenAlex key is
   set, OpenAlex is asked without a key.
5. Compare the best candidate's title, authors and year with your entry.

An entry is reported as **not found** only when CrossRef and at least one more
general index (OpenAlex, Semantic Scholar or DBLP) answered and none of them has
a record with a similar title. No single index is required, so one that is down
or refuses automated requests does not stop the check. When fewer indexes
answered, the entry "could not be checked" (a warning, never an error). When an
index knows another work with the same title (by other authors and from another
year) and none found the entry, a title of six words or more gets one more
CrossRef query, for the title and the entry's authors. If it finds the entry's
own record, that record decides. If no record with this title lists any of the
entry's authors, the entry is `reference-metadata-mismatch`, naming the work
that has the title: the entry's authors and year are wrong. Otherwise it is
`reference-ambiguous` (a warning): a short title is often shared, and the cited
work may be in no index under it ("Generative Adversarial Nets" is in dblp, not
in CrossRef or OpenAlex). In the 2026-12-04 benchmark this query raised the
detection of entries with wrong authors and year from 6 to 21 of 30, with no
real entry reported. Add the DOI or arXiv id to settle the rest.

OpenReview is not asked: it answers automated requests with a browser check.
A paper that no index has yet but whose entry links to its OpenReview page
(`openreview.net/forum?id=…`) is reported as "could not be checked", not as
not found; open the link to confirm it.

Entries that are websites, software, datasets, standards or manuals are not
looked up. An entry with a DOI or arXiv id is judged by that identifier alone.
When doi.org could not check the DOI and the work was found another way, the
entry is verified only if the record found carries the same DOI. A record with
another DOI is a mismatch; a record without a DOI leaves the DOI unchecked, and
the entry "could not be checked".

Titles in any script are compared by their own letters: Cyrillic, Greek,
Arabic, Chinese, Japanese and so on (diacritics are ignored, and each Chinese or
Japanese character counts as a word). A title with no letter or digit at all
(`title = {???}`) cannot be searched; such an entry is never reported as not
found.

Results are cached in your user cache folder (`~/.cache/overfull`, see
[Configuration](./config.md#cache)), so repeat runs are fast and make few
network requests. The cache is kept outside the project so it cannot be
committed: a committed cache could make a made-up reference look verified.
`overfull check --project-cache` (or `OVERFULL_REFS_CACHE=project`) moves it
into `.overfull/cache/refs.json`; that opt-in is ignored in CI and when the
cache path goes through a symlink. `references.cache: project` in `overfull.yml`
is ignored: a project cannot choose to trust its own cache.

A found record is reused for 30 days and a "not found" answer for 1 day (new
DOIs and new indexing appear quickly). A timeout, a server error or a bot wall
is never cached. Run `overfull check --refresh` (`refresh: true` in the core API) to
ignore stored answers, ask the indexes again and store the new ones.

An index that times out or answers with a server error twice in a row is
skipped for the rest of the run, so one slow service cannot stall the check. A
request must start answering within 4 seconds and finish within 10 (Europe PMC,
which searches before it starts answering, gets the whole 10). DBLP
and arXiv are slow to ask (DBLP's SPARQL service takes one query a second, two
per title; arXiv one request every 3 seconds), so they are asked only about the
entries CrossRef did not find; arXiv and OpenAlex are then asked at the same
time.

Requests to CrossRef are spaced to stay inside its limits: one at a time,
about 1.1 seconds apart, in the public pool; up to three at a time, about 0.35
seconds apart, with a `mailto` (see [Configuration](#configuration)). arXiv
requests are 3 seconds apart, as arXiv asks.

## What leaves your machine

This is the one list of what Overfull sends to outside services. Only the
references check, `overfull cite`, `overfull guard --staged` and the MCP
`check` and `cite` tools send anything, and only about the entries they look
up. Your `.tex` sources, PDF, log and the rest of the `.bib` file never leave
your machine. `--offline` sends nothing. Each service also sees your IP address,
as with any web request, and caches mean a repeat run asks again only for what
changed or expired.

Command line, Action and MCP server:

| Service | Host | What it receives | When |
| --- | --- | --- | --- |
| doi.org | `doi.org` | The DOI | An entry with a DOI; `cite <doi>`; `cite` of a preprint whose published version has a DOI. doi.org passes the request on to the DOI's registration agency (for example CrossRef, or DataCite through `data.crosscite.org`), which then sees the DOI too. |
| CrossRef | `api.crossref.org` | Title, first author's surname and year; the DOIs of matched works; your `mailto` if set | Title search for an entry without a DOI or other identifier, `cite "<title>"` (with `--author` and `--year`), and `cite arXiv:<id>` when the arXiv record names no published DOI (to find the published version). The retraction check asks for the DOIs of the works that matched, up to 40 per request. |
| DBLP | `dblp.org` | Title | Title search, also for the published version of a preprint cited by its arXiv id. |
| DBLP SPARQL | `sparql.dblp.org` | Words of the title; dblp record ids | Title search, when `dblp.org` answers with a bot wall or not at all. |
| arXiv | `export.arxiv.org` | arXiv ids; title | An entry with an arXiv id (one request for many ids), `cite arXiv:<id>`, and the second wave of a title search. |
| OpenAlex | `api.openalex.org` | Title; a DOI, or arXiv's DOI `10.48550/arXiv.<id>`; your `mailto` and `OPENALEX_API_KEY` if set | A DOI or arXiv id when doi.org or arXiv cannot answer. Title search when `OPENALEX_API_KEY` is set, and without a key when DBLP gave no answer. |
| Semantic Scholar | `api.semanticscholar.org` | Title; `SEMANTIC_SCHOLAR_API_KEY` if set | Title search, only when the indexes above found nothing. |
| Europe PMC | `www.ebi.ac.uk` | PubMed id or PubMed Central id; title | An entry or `cite` with a PMID or PMCID, and the last title search fallback. |
| ACL Anthology | `aclanthology.org` | ACL Anthology id | An entry or `cite` with an Anthology id or URL. |

The browser check on the website reads your files in the browser and never
uploads them. With "Verify references online" on, it asks only the services
that accept requests from web pages:

| Service | Host | What it receives |
| --- | --- | --- |
| doi.org | `doi.org` | The DOI, or arXiv's DOI of a preprint. doi.org passes it on to the registration agency: CrossRef, or DataCite at `data.crosscite.org`. |
| CrossRef | `api.crossref.org` | Title, first author's surname and year. |
| OpenAlex | `api.openalex.org` | Title; a DOI or arXiv's DOI of a preprint. |

The page may only connect to these hosts (its Content Security Policy). So it
resolves DOIs registered with CrossRef and DataCite (Zenodo, figshare, arXiv,
many datasets and software), but not DOIs from other registration agencies,
such as mEDRA, JaLC or KISTI: doi.org sends those to the agency's own host,
which the page may not reach, and the entry is reported as not checked. Run
`overfull check` for them: the command line is not limited to these hosts. The page does
not ask arXiv, DBLP, Semantic Scholar, Europe PMC or the ACL Anthology either.

Other commands that use the network send nothing about your paper:
`overfull doctor` asks `api.crossref.org` for an empty result to see whether it
answers; `overfull build` with Docker pulls the TeX Live image from Docker Hub and, when a
TeX package is missing from the image, downloads it from a CTAN mirror.

## The outcomes

| Outcome | Rule id | Severity | Meaning |
| --- | --- | --- | --- |
| `verified` | none | none | Found, and title, authors and year match. |
| `mismatch` | `reference-metadata-mismatch` | warning | Found, but the year, authors or title differ meaningfully. |
| `mismatch` (wrong work) | `reference-doi-wrong-work`, `reference-arxiv-wrong-work` | error | The entry's DOI or arXiv id exists but belongs to a different paper (other title or authors). Find the right identifier, or re-add the entry with `overfull cite "<title>"`. Do not re-add it from the wrong identifier. |
| `not-found` | `reference-not-found` | error | An article, inproceedings, conference or incollection entry with no similar record in any index, or an entry whose DOI or arXiv id does not exist. |
| `unverifiable` | `reference-unverifiable` | info | Not the kind of thing indexes cover (websites, software, standards, datasets, manuals), a book, thesis or report that no index has, or an entry opted out. |
| `unverifiable` (shared title) | `reference-ambiguous` | warning | An index has a work with this title, by other authors or from another year, and none found the entry. In the JSON result, `ambiguous` names that work. |
| `error` | `reference-lookup-failed` | warning | The lookup itself failed (a timeout, rate limit or service error). |

A failed lookup says nothing about your entry; run the check again later. The
cache means a second run only retries what failed.

The references check also reports problems that are not lookup outcomes:
`citation-key-missing` (error: a `\cite` key that no `.bib` file defines),
`bib-parse-error` (error, or warning for a duplicate field or undefined macro:
a malformed entry), `bib-outside-project` (warning: the document names a `.bib`
outside the project folder, for example `\bibliography{../shared/refs}`; it is
not read, so its entries were not checked; pass it with `--bib` from a project
that contains it, or move it in), `reference-unproven` and
`reference-not-reverified` (see [Provenance](#provenance)), and
`refs-cache-ignored` (info, see [Configuration](./config.md#cache)).

Seven more rules look at the entries themselves:

| Rule id | Severity | Meaning |
| --- | --- | --- |
| `reference-retracted` | error | CrossRef records the matched work as retracted or withdrawn (its `updated-by` data, which includes Retraction Watch). The message names the notice. Asked once per 40 DOIs; answers are kept for one day. |
| `reference-published-version` | info | An arXiv entry whose arXiv record names a published DOI. Cite the published version with `overfull cite <doi>` if your venue prefers it. |
| `reference-duplicate` | warning | Two entries with the same DOI, the same arXiv id, or the same title and year. Works offline. |
| `reviewer-flagged-reference` | warning | proofback placed a note that is still open (`open` or `discuss`) on a line that cites the reference, or on its `.bib` entry, and the reference differs from its record, was not found or could not be verified. Reads `.proofback/rounds/`; never prints reviewer text. Run `proofback show` to read the note. |
| `reference-truncated-authors` | info | The `author` field ends with `and others`, `et al.` or an ellipsis, so the entry names only some of its authors. Works offline; the `.bib` is never edited. |
| `reference-unprotected-acronym` | warning | The `title` has an acronym or mixed-case name (`BERT`, `GPT-4`, `ImageNet`) outside braces, which sentence-case styles print in lowercase. Works offline; the `.bib` is never edited. |
| `reference-inconsistent-venue` | info | The same venue (NeurIPS, ICML, ICLR, CVPR, ACL and similar) is spelled two or more ways in `booktitle` or `journal`. Works offline; the message names the most common spelling. Findings and workshops are not compared. The `.bib` is never edited. |
| `reference-missing-venue-doi` | info | An `article`, `inproceedings`, `conference` or `incollection` entry has no `journal` or `booktitle`, or has no `doi` or `url`. Preprint entries (with `eprint`, or an arXiv venue) are skipped. Works offline. The `.bib` is never edited. |
| `reference-uncited` | info | No `\cite` uses the entry. Off by default: set `references.reportUncited: true`. Needs the cited keys from the `.aux`, `.bcf` or sources. |
| `reference-retraction-unchecked` | info | CrossRef could not be asked about some matched works (a request failed). The ones it answered for were checked; the message names the reason and the entries. |

## Why it never says "fake"

`not-found` means "no index we searched has this". That is strong evidence for
an invented reference when the entry is a recent journal article, and weak
evidence for an old book chapter, a workshop paper, or a thesis from a small
university. Overfull reports what it observed and leaves the judgement to you.

## False positives

Common reasons a real work shows as `not-found` or `mismatch`:

- The title in your entry is abbreviated, translated or has LaTeX markup that
  changes words.
- The work is a preprint and its published version has a different title or
  year. Cite the version you read.
- The venue is not indexed by CrossRef or DBLP (some workshops, regional
  journals, theses).
- Authors are listed differently (initials, transliteration, "and others").

The fastest fix is to add a `doi` field. If there is no DOI, check the title
character by character.

## Adding entries that pass

Let Overfull write the entry from the index:

```sh
overfull cite 10.1145/3442188.3445922
overfull cite arXiv:1706.03762
overfull cite "Attention Is All You Need"
overfull cite "Literate programming" --author Knuth
overfull cite 10.1145/3442188.3445922 --key bender2021 --dry-run
```

`--dry-run` prints the entry without writing it. `--bib` chooses the file when
you have several, and `--key` sets the citation key. If the lookup is not
confident, `cite` writes nothing and exits with 1. If a title matches several
works, it lists them with their DOIs and writes nothing; pick one by DOI or add
`--author` and `--year`. `cite` never overwrites an existing entry. The `.bib`
file must be inside the project.

## Opting an entry out

For an entry you know is right but cannot be verified, either add a note field:

```bibtex
@misc{internal-report-2024,
  title = {Internal Evaluation Report},
  note  = {overfull: skip},
}
```

or list its key in `overfull.yml`:

```yaml
references:
  ignore: [internal-report-2024, rfc9110]
```

Opted-out entries are reported as `reference-unverifiable` (info, reason "skipped
by author"). Opting out is visible in the source, so co-authors and reviewers can
see which entries were not checked. Agents are told never to add opt-outs
themselves.

## Provenance

`overfull cite` marks what it writes:

```bibtex
  x-overfull = {cite doi.org 2026-11-09 514dc6c201be}
```

The last part is a hash over the entry's type, key, title, authors, year, DOI
and eprint. Editing any of them by hand breaks it, and a marker without a
matching hash counts as no marker. The hash is tamper-evident, not
authentication: anyone can recompute it. The guarantee is verification against
the indexes; the marker only records that an entry came from real metadata.

With `references.requireCite: true` (the templates set it), every cited entry
that is not verified needs an intact marker and a DOI, eprint or URL, else
`reference-unproven` (error). Offline, that is still checked: entries with a
valid marker get `reference-not-reverified` (warning), entries without one are
errors. Books, websites and software follow the same rule; for one that
`overfull cite` cannot add, the author (never an agent) adds
`note = {overfull: author-provided}`, reported as a note (`info`) and not
verified. Only the author may write this note: it says the author vouches for the
entry, so an agent that adds it defeats the check. So that a person sees them,
the Markdown report (the Action's job summary) lists these entries in one line,
"Vouched for by the author, not verified", and `overfull guard --staged` lists
the new ones when it lets a commit through.

**Writing entries by hand.** With `requireCite` on, an entry you type yourself
passes when it verifies against the indexes (a correct DOI is usually enough)
or when you add `note = {overfull: author-provided}`. Anything else is
`reference-unproven`. If you do not use agents at all, set
`requireCite: false`: every entry is still looked up, but none needs a marker
or note.

## Configuration

```yaml
references:
  mailto: you@example.org   # sent to CrossRef (and OpenAlex) as a contact address
  ignore: [rfc9110]
  requireCite: true         # unverified entries need an `overfull cite` marker or an author-provided note
  reportUncited: false      # true: report entries that nothing cites (reference-uncited)
```

`mailto` puts your requests in CrossRef's "polite pool", which is faster and more
reliable. CrossRef counts requests per contact address, and without one every
user shares the slower public pool, so Overfull has to wait longer between
requests (see [How it works](#how-it-works)). You can also set it with the
`OVERFULL_MAILTO` environment variable or `--mailto`. In CI without one (and
without `OPENALEX_API_KEY`), the report adds an info note, `refs-no-contact`;
[Reference lookups in CI](./action.md#reference-lookups-in-ci) shows how to pass
both from a repository variable and a secret.

`overfull init` (for a new project and with `--here`) offers to fill in
`mailto` from `git config user.email`. It asks on a terminal and writes the
address only when you answer yes; without a terminal it writes nothing and
prints a one-line hint. It is sent only to CrossRef and OpenAlex. `mailto` does not turn
OpenAlex on. OpenAlex title search runs only when the `OPENALEX_API_KEY`
environment variable is set; it is not an `overfull.yml` key, so the key stays out
of your repository.

Keys are free and worth setting in CI. Without a key, OpenAlex counts requests
against a daily budget shared by every machine behind the same IP address, and
shared CI runners use it up quickly; the check then has one index fewer and
reports more entries as "could not be checked". Get a key at
[help.openalex.org/api/authentication](https://help.openalex.org/api/authentication/)
and pass it as a secret (see [GitHub Action](./action.md)).

`SEMANTIC_SCHOLAR_API_KEY`, when set, is sent to Semantic Scholar for a higher
rate limit; without it the shared public limit applies. Like the OpenAlex key,
it is read from the environment only.

## Offline

```sh
overfull check --offline
```

The references check is skipped with the reason "offline: references were not
looked up". Missing citation keys, `.bib` syntax errors and, with
`requireCite`, entries without provenance are still reported.
Other checks run normally.
