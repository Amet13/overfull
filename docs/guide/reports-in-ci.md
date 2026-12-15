---
title: Reports in CI
description: Which Overfull report format to use in CI, in an editor and in review, how to write several from one run, how to read the JSON with jq, and how to run it in GitLab CI or another CI service.
order: 6
section: Start
---

One `overfull check` run can write every report format. Pick the format for the
reader: a person in review, an editor, or a script.

| Reader | Format | Flag |
|---|---|---|
| Reviewer on a pull request | Markdown summary | `--markdown` |
| Reviewer who wants to click through | Self-contained HTML | `--html` |
| GitHub file annotations | Workflow commands | `--annotations` |
| GitHub Code scanning | SARIF 2.1.0 | `--sarif` |
| Editor, Vim quickfix, Emacs compile | `file:line:col: severity: message [rule]` | `--gcc` |
| Scripts, agents, dashboards | JSON, validated by [`report.schema.json`](https://github.com/Amet13/overfull/blob/main/docs/schema/report.schema.json) | `--json` |

Only one format goes to stdout. To get several from one run, add `--write`
once for each file. The exit code does not depend on the format:

```sh
overfull check --offline \
  --write json=overfull.json \
  --write html=overfull.html \
  --write sarif=overfull.sarif \
  --write markdown=overfull.md
```

Exit code 0 means pass, 1 means problems (see [exit codes](./cli.md#exit-codes)).
Use `--fail-on warning` to also fail on warnings, and `--fail-on never` to
publish the reports and decide later.

## Read the JSON with jq

Problems sit under each check. The fields below are in the schema; new fields
are only ever added.

```sh
# Number of errors
jq '[.checks[].problems[] | select(.severity == "error")] | length' overfull.json

# One line per problem: rule, file:line, message
jq -r '.checks[].problems[]
  | "\(.rule)\t\(.location.file // "-"):\(.location.line // 0)\t\(.message)"' overfull.json
```

Check `schema_version` before relying on a field, and treat an unknown `rule`
as a problem of unknown kind rather than an error in your script.

## GitHub Actions

The [Action](./action.md) writes the job summary, annotations and SARIF for you.
GitHub shows at most 10 errors and 10 warnings per step as annotations, so use
the SARIF upload or the HTML report for the full list.

## GitLab CI and other services

Overfull is a command-line tool, so any CI service can run it after the build.
Keep the reports as job artifacts, and let the job fail on exit code 1:

```yaml
overfull:
  image: debian:stable-slim
  before_script:
    - apt-get update && apt-get install -y curl ca-certificates poppler-utils
    - curl -fsSL https://amet13.github.io/overfull/install.sh | sh
    - export PATH="$HOME/.local/bin:$PATH"
  script:
    - overfull check --offline --write html=overfull.html --write json=overfull.json
  artifacts:
    when: always
    paths: [overfull.html, overfull.json]
```

`when: always` keeps the reports when the job fails. This job has no
TeX Live, so build the PDF in an earlier job and pass the build outputs
(`.log`, `.pdf`, `.aux`) on as artifacts. The same two lines work on any CI
service that can store files. For a service that reads annotations in its own
format, convert the JSON with `jq`.

## Overleaf and other hosted editors

Overleaf compiles in the cloud and does not run Overfull. Download the
project as a zip and use the [browser check](https://amet13.github.io/overfull/check/),
which reads the log, `.bib`, PDF or zip locally and uploads nothing. See also
[Migrate from Overleaf](./migrate-from-overleaf.md).
