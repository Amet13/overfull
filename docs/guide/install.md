---
title: Install
description: Run Overfull with only Docker or a single-file download from GitHub Releases, in a VS Code Dev Container, alongside Overleaf through Git, or from source.
order: 2
section: Start
---

Overfull is not on npm and needs no Node.js install. Pick one. All of
them run the same checks.

| You have | Use |
| --- | --- |
| Docker only | The Docker image and the template Makefile |
| Node.js 22 or newer | The [one-line installer](#one-line-install): on Linux and macOS it installs `overfull.cjs`, 2.6 MB; builds then need a local TeX Live or Docker |
| No Docker, no Node | The [one-line installer](#one-line-install), [Homebrew, Scoop or Nix](#homebrew-scoop-and-nix), or the single-file download from GitHub Releases: an executable that carries its own Node.js; builds then need a local TeX Live |
| Git, Node.js 22+, pnpm and Docker | [From source](#from-source), to work on Overfull itself |
| VS Code + Docker | The Dev Container |
| Overleaf | Git sync to a local or GitHub copy |

## Docker only

Start with `ghcr.io/amet13/overfull:4-slim`. It has TeX Live's basic scheme plus
LuaLaTeX and XeLaTeX, the recommended LaTeX packages and fonts, biblatex and Biber,
latexdiff, the classes of the built-in venue profiles (IEEEtran, acmart, llncs,
elsarticle, REVTeX), common packages and the Fira and Inconsolata fonts, along with
poppler, qpdf, veraPDF, Node.js and the `overfull` CLI. You do not need to install
TeX or Node. When a document needs a package the image lacks, `overfull build`
installs it from CTAN and builds again, for any user. `overfull build --engine docker`
uses this image by default, and the templates' workflows use it too.

The other images:

- `ghcr.io/amet13/overfull:4-check` has no TeX Live and only checks.

v4 has no full TeX Live image: slim installs what a document needs.
The last full image, `ghcr.io/amet13/overfull:3`, stays available for a document
that must build without network access, but gets no more updates. See
[the Docker README](https://github.com/amet13/overfull/blob/main/docker/README.md).

> **New to Docker?** Install [Docker Desktop](https://docs.docker.com/desktop/)
> (macOS, Windows) or [Docker Engine](https://docs.docker.com/engine/install/)
> (Linux) and start it. The first build downloads the image (about 0.7 GB for
> slim), so allow a few minutes. After that, builds take seconds.

In a project made from an Overfull template, the Makefile uses the image for
you:

```sh
make build     # compile the PDF in Docker
make check     # run all checks
make help      # list every target
```

To run the CLI directly in the image, mount your project and run as yourself, so
the files it writes belong to you:

```sh
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -v "$PWD":/work -w /work ghcr.io/amet13/overfull:4-slim overfull check
```

`HOME=/tmp` gives that user a writable home. The images also work with a read-only
root filesystem (`--read-only --tmpfs /tmp`); LuaLaTeX then rebuilds its font list
once per container (a few seconds).

The image tag matches the Overfull major version. The template pins it in
`overfull.yml` under `build.image`.

## One-line install

Installs `overfull` for your system, checks it against the release's
`SHA256SUMS`, and puts it in `~/.local/bin` (Windows: `%LOCALAPPDATA%\overfull\bin`).
No `sudo`. If the checksum does not match, nothing is installed.

On Linux and macOS with Node.js 22 or newer on `PATH`, it installs `overfull.cjs`
(2.6 MB) and a two-line `overfull` launcher that runs it with that Node.js: about a
second to install. Otherwise, and always on Windows, it installs the executable
that carries its own Node.js (a 50 MB download, 150 MB on disk). Set
`OVERFULL_NATIVE=1` to get the executable anyway, for example if you switch Node.js
versions often. If Node.js later goes missing, the launcher says so and prints that
command.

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
Set `OVERFULL_VERSION=v4.0.0` to install a specific release and
`OVERFULL_INSTALL_DIR` to install somewhere else. Native builds exist for Linux
(x64, arm64), macOS (Apple silicon and Intel) and Windows (x64); anywhere else
(FreeBSD, Linux on RISC-V), `install.sh` works with Node.js 22 or newer, or use
Docker.

To do it by hand, download your file from
[GitHub Releases](https://github.com/amet13/overfull/releases)
(`overfull.cjs`, run with `node overfull.cjs`; or `overfull-linux-x64`, `overfull-linux-arm64`, `overfull-darwin-arm64`, `overfull-darwin-x64`,
`overfull-win-x64.exe`), check it with `sha256sum -c --ignore-missing SHA256SUMS`
(and, with the GitHub CLI, `gh attestation verify overfull-linux-x64 --repo amet13/overfull`),
and rename an executable to `overfull` and make it executable.

Each executable is about 150 MB, almost all of it the Node.js runtime it carries.
Since 3.1.1 every release also has a gzip copy (`overfull-linux-x64.gz` and so on,
about 50 MB, also listed in `SHA256SUMS`); the installers download that one and
check both the compressed file and the unpacked executable. By hand:
`gzip -d overfull-linux-x64.gz`.

## Homebrew, Scoop and Nix

This repository is also a Homebrew tap, a Scoop bucket and a Nix flake. They
install the same executables from GitHub Releases, checked against the release's
`SHA256SUMS`, and are updated by a pull request after each release.

Homebrew (macOS Apple silicon and Intel, Linux x64 and arm64):

```sh
brew tap amet13/overfull https://github.com/Amet13/overfull
brew install amet13/overfull/overfull
```

Scoop (Windows x64):

```powershell
scoop bucket add overfull https://github.com/Amet13/overfull
scoop install overfull/overfull
```

Nix (Linux x64 and arm64, macOS):

```sh
nix run github:Amet13/overfull -- --version
nix profile install github:Amet13/overfull
```

`brew upgrade` and `scoop update` pick up a new release once its pull request is
merged. Adding the tap or the bucket clones this repository.

## Release download

Each release includes a single-file `overfull` download on
[GitHub Releases](https://github.com/amet13/overfull/releases). Put it on your
`PATH` and run `overfull doctor`. Overfull is not on npm and never will be: a
package named `overfull` on npm or any other registry is not this project, so do
not run `npx overfull` or `npm install overfull`.

`overfull build` uses a local `latexmk` if one is installed and falls back to
Docker otherwise. Force one with `--engine local` or `--engine docker`.

Reference lookups go to CrossRef, doi.org, arXiv, DBLP, OpenAlex, Semantic
Scholar, the ACL Anthology and Europe PMC (see
[What leaves your machine](./references.md#what-leaves-your-machine)). They need network access. Use
`overfull check --offline` to skip them.

## Dev Container and VS Code

The templates include a Dev Container configuration that uses the Overfull image.
To use an image you built from a clone instead, set `"image"` in
`.devcontainer/devcontainer.json` to it (`overfull:dev`).

1. Install [VS Code](https://code.visualstudio.com/), Docker, and the
   [Dev Containers extension](https://marketplace.visualstudio.com/items?itemName=ms-vscode-remote.remote-containers).
2. Open the project folder and choose **Reopen in Container**.
3. Open `main.tex` and save. LaTeX Workshop builds the PDF in the container.
4. Run `make check` in the VS Code terminal.

GitHub Codespaces uses the same configuration, so you can work in a browser.

## Overleaf

You can keep writing in Overleaf and run Overfull on a Git copy of the project.
Overleaf's Git integration and GitHub sync are paid features; check Overleaf's
current plans. See [Use with Overleaf](./migrate-from-overleaf.md) for the
steps and for moving builds to GitHub Actions.

## From source

```sh
git clone https://github.com/amet13/overfull.git
cd overfull
pnpm install && pnpm build
make image IMAGE=overfull:dev      # builds the Docker image locally (9–10 GB on disk)
```

`node packages/cli/dist/bin.js` is the `overfull` command. Make it short with an
alias, and point builds at your local image:

```sh
alias overfull="node $PWD/packages/cli/dist/bin.js"
export OVERFULL_IMAGE=overfull:dev
overfull doctor                    # what is installed, what is missing
overfull init paper ../my-paper
```

In a project made from a template, pass the image to `make`:

```sh
cd ../my-paper
make build IMAGE=overfull:dev
make check IMAGE=overfull:dev
```

## Check the installation

```sh
overfull doctor
```

It reports the Node.js and Overfull versions, whether `latexmk`, LuaLaTeX, Biber,
poppler, veraPDF, latexdiff, Git and Docker are available, whether the Docker
image is pulled, whether CrossRef is reachable, whether `overfull.yml` is valid,
and what each missing tool disables. It exits with 1 when nothing can build the
document (no local TeX Live and no usable Docker image). `overfull doctor --json`
prints the same as JSON.
