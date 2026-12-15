# Overfull Docker images

Two images, each multi-arch (linux/amd64, linux/arm64) with a build provenance
attestation (`gh attestation verify oci://ghcr.io/amet13/overfull:0-slim --repo amet13/overfull`).
Tags follow the release: the major (`4`), the minor (`4.0`) and the full version
(`4.0.<patch>`), plus `edge` (main) and `sha-<commit>`, each with the image's suffix.
v4 has no full TeX Live image: the `:3` tags, the full one included,
stay in the registry as they were.

| Image | What it has | Download |
| --- | --- | --- |
| `ghcr.io/amet13/overfull:0-slim` | TeX Live's basic scheme + LuaLaTeX and XeLaTeX, the recommended LaTeX packages and fonts, biblatex/biber, latexdiff, the venue classes and common packages; installs any other package from CTAN on demand | about 0.7 GB |
| `ghcr.io/amet13/overfull:0-check` | no TeX Live: checks a PDF, log and bibliography built elsewhere | about 0.18 GB |

Both have the `overfull` CLI (one native binary, no Node.js), veraPDF
(command line only, run by OpenJDK 25), poppler and git. The TeX images add fonts (Microsoft core fonts,
GNU FreeFont, TeX Gyre), qpdf, latexmk, biber and latexdiff.

`docker run --rm ghcr.io/amet13/overfull:0-slim overfull --version` prints the CLI
version, which matches the tag. The working directory is `/work`, marked as a safe
git directory for `overfull diff`.

## Which one

- **Slim** first: for most papers and theses, and in CI. It is the default of
  `overfull build --engine docker` (`build.image` in `overfull.yml`, `--image` or
  `OVERFULL_IMAGE` change that) and what the templates' workflows use. Beyond the
  basics it has the classes of the built-in venue profiles (IEEEtran, acmart, llncs,
  elsarticle, REVTeX) with what they load, enumitem, multirow, titlesec, xurl,
  algorithm2e, algorithmicx, tcolorbox, tikz-cd, threeparttable, makecell, adjustbox,
  newtx, glossaries, lipsum, fontawesome5, and the Fira, Fira Math, Inconsolata and
  Libertine fonts. When `overfull build` finds a missing package (`File 'x.sty' not
  found`) or biblatex style (`Style 'x' not found`), it looks it up with `tlmgr`,
  installs it and builds again, as any user: the TeX Live tree is writable for
  everyone. It does this inside the image and also from the host with
  `--engine docker`, where the package lives in a container kept for that one build.
  Only `overfull build` installs; plain `latexmk` does not. After the yearly TeX Live
  release, or when tlmgr must update itself first, it switches to the frozen
  repository of TeX Live 2026 or runs `tlmgr update --self`.
- **Offline builds**: slim installs missing packages from CTAN, so its first build of
  such a document needs the network. For a build without network access, run a
  build once with network and keep that container, or pin the last full image,
  `ghcr.io/amet13/overfull:3` (TeX Live 2026, no further updates).
- **Check** when the PDF is built elsewhere and you only want the checks, veraPDF
  included.

`:3-medium`, the image slim replaced, was another name for slim in 3.x; v4 has no
`-medium` tags.

## Run it as yourself

Run the images with your own user, so the files they write belong to you, and give
that user a writable home:

```sh
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -v "$PWD:/work" -w /work ghcr.io/amet13/overfull:0-slim overfull build
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp \
  -v "$PWD:/work" -w /work ghcr.io/amet13/overfull:0-check overfull check
```

This is what the CLI (`build --engine docker`, `diff`, `pages`) and the template
Makefiles do. LaTeX starts as fast for any user as for root: LuaLaTeX's font list
is built into the image and readable by everyone. A read-only root filesystem works
too (`--read-only --tmpfs /tmp`); LuaLaTeX then rebuilds its font list once per
container, which takes a few seconds.

The images have no non-root `USER` and run as root when you pass no `--user`:
GitHub Actions jobs that run in a container (`container:`, as the templates'
workflows do) need root to write to the checked-out workspace.

## How the templates use it

The template `Makefile`s run `overfull` when it is installed and otherwise the image
pinned in `overfull.yml`. The template CI workflow (`.github/workflows/preflight.yml`)
runs its job inside the slim image, and `.devcontainer/devcontainer.json` opens VS
Code in the full one.

## Build it

The build context is the repository root:

```sh
docker build -f docker/Dockerfile -t overfull:dev .                              # full
docker build -f docker/Dockerfile --build-arg TEX_FLAVOR=slim -t overfull:slim .  # slim
docker build -f docker/Dockerfile --target check -t overfull:check .              # no TeX
```

Stages: `builder` (compiles the CLI with Rust, installed by `rustup-init` checked
against its SHA-256; no TeX Live, so a code change never rebuilds a TeX layer), `verapdf` (veraPDF, and a
Java runtime cut down with `jlink` for the check image), `texbase-full` /
`texbase-slim`, `tex` (+ fonts, poppler, qpdf, veraPDF), `check`, and `overfull`
(the default target). The CLI is the last, small layer. `docker build -f docker/Dockerfile --target binary --output type=local,dest=out .` writes just the binary (`out/overfull`): release.yml builds the Linux executables that way.

The builds are pinned so a rebuild gives the same image: base images by digest
(Dependabot moves them), `rustup-init` and veraPDF by SHA-256, the Rust toolchain by version (`RUST_VERSION`), and the Debian packages of
the TeX images by a snapshot.debian.org date (`DEBIAN_SNAPSHOT`, at least as new as
both TeX Live bases). The Microsoft core fonts are downloaded from SourceForge and
checked against their SHA-256, so a missing or changed file fails the build.
`scripts/update-pins.mjs` (weekly in `maintenance.yml`) moves the Rust, veraPDF and
snapshot pins.

The check image's Java holds only the modules veraPDF uses. After a veraPDF update,
run it on a PDF that passes and one that fails (`verapdf -f ua2 paper.pdf` on a
template's PDF passes; `-f ua1` on the same file fails); a missing module shows as
a `NoClassDefFoundError`. Add the module to the `jlink` line in the `verapdf` stage.
`.dockerignore` is an allow-list: a new `COPY` needs a line there.

`docker/smoke/slim.sh` checks the slim image's promises offline (each venue class,
the common packages, XeLaTeX, the fonts, latexdiff):

```sh
docker run --rm --network none -u 1000:1000 -e HOME=/tmp \
  -v "$PWD/docker/smoke:/smoke:ro" overfull:slim sh /smoke/slim.sh
```

Behind a TLS-intercepting proxy, pass its CA certificate as a build secret; it is
trusted only during download steps and never stored in the image:

```sh
docker build --secret id=build_ca,src=/path/to/ca.crt -f docker/Dockerfile .
```

Template Makefiles accept another image: `make build IMAGE=overfull:slim`.
