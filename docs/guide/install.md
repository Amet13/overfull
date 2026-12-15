---
title: Install
description: Install Overfull with the one-line installer or a single-file download from GitHub Releases, alongside Overleaf through Git, or from source.
order: 2
section: Start
---

Overfull is not on npm and needs no Node.js install: it is one native executable.
Pick one. All of them run the same checks.

| You have | Use |
| --- | --- |
| Anything | The [one-line installer](#one-line-install) or the single-file download from GitHub Releases |
| No local TeX Live | Docker: `overfull build` then compiles in the official `texlive/texlive` image |
| Git and Rust | [From source](#from-source), to work on Overfull itself |
| Overleaf | Git sync to a local or GitHub copy |

## One-line install

Installs `overfull` for your system, checks it against the release's
`SHA256SUMS`, and puts it in `~/.local/bin` (Windows: `%LOCALAPPDATA%\overfull\bin`).
No `sudo`. If the checksum does not match, nothing is installed.

It installs the native executable (about 16 MB; it needs no Node.js).

When the [GitHub CLI](https://cli.github.com/) is installed and logged in
(`gh auth login`), the installer also runs
`gh attestation verify <file> --repo amet13/overfull`, which checks that the file
was built by this repository's release workflow. If that check fails, nothing is
installed. Without `gh` the step is skipped and the checksum is the only check.

Linux (x64, arm64) and macOS (Apple silicon):

```sh
curl -fsSL https://amet13.github.io/overfull/install.sh | sh
```

Windows (x64), in PowerShell:

```powershell
irm https://amet13.github.io/overfull/install.ps1 | iex
```

The installer prints a `PATH` line if the directory is not on your `PATH`.
Set `OVERFULL_VERSION=v0.4.0` to install a specific release and
`OVERFULL_INSTALL_DIR` to install somewhere else. Native builds exist for Linux
(x64, arm64), macOS (Apple silicon and Intel) and Windows (x64); anywhere else
(FreeBSD, Linux on RISC-V), build from source (`cargo build --release -p overfull-cli`).

To do it by hand, download your file from
[GitHub Releases](https://github.com/amet13/overfull/releases)
(`overfull-linux-x64`, `overfull-linux-arm64`, `overfull-darwin-arm64`, `overfull-darwin-x64`,
`overfull-win-x64.exe`), check it with `sha256sum -c --ignore-missing SHA256SUMS`
(and, with the GitHub CLI, `gh attestation verify overfull-linux-x64 --repo amet13/overfull`),
and rename an executable to `overfull` and make it executable.

Each executable is about 16 MB. Every release also has a gzip copy (`overfull-linux-x64.gz` and so on,
also listed in `SHA256SUMS`); the installers download that one and
check both the compressed file and the unpacked executable. By hand:
`gzip -d overfull-linux-x64.gz`.

## Release download

Each release includes a single-file `overfull` download on
[GitHub Releases](https://github.com/amet13/overfull/releases). Put it on your
`PATH` and run `overfull doctor`. Overfull is not on npm and never will be: a
package named `overfull` on npm or any other registry is not this project, so do
not run `npx overfull` or `npm install overfull`.

`overfull build` uses a local `latexmk` if one is installed and falls back to
Docker otherwise, in the `texlive/texlive` image (set another with `build.image` in
`overfull.yml`, `--image` or `OVERFULL_IMAGE`). Force one engine with `--engine local` or
`--engine docker`.

Reference lookups go to CrossRef, doi.org, arXiv, DBLP, OpenAlex, Semantic
Scholar, the ACL Anthology and Europe PMC (see
[What leaves your machine](./references.md#what-leaves-your-machine)). They need network access. Use
`overfull check --offline` to skip them.

## Overleaf

You can keep writing in Overleaf and run Overfull on a Git copy of the project.
Overleaf's Git integration and GitHub sync are paid features; check Overleaf's
current plans. See [Use with Overleaf](./migrate-from-overleaf.md) for the
steps and for moving builds to GitHub Actions.

## From source

```sh
git clone https://github.com/amet13/overfull.git
cd overfull
cargo build --release -p overfull-cli
```

`target/release/overfull` is the `overfull` command. Make it short with an alias:

```sh
alias overfull="$PWD/target/release/overfull"
overfull doctor                    # what is installed, what is missing
overfull init paper ../my-paper
```

## Check the installation

```sh
overfull doctor
```

It reports the Overfull version, whether `latexmk`, LuaLaTeX, Biber,
poppler, veraPDF, latexdiff, Git and Docker are available, whether the Docker
image is pulled, whether CrossRef is reachable, whether `overfull.yml` is valid,
and what each missing tool disables. It exits with 1 when nothing can build the
document (no local TeX Live and no usable Docker image). `overfull doctor --json`
prints the same as JSON.
