# Makefile — shortcuts for building and checking the document.
#
# Needs the `overfull` CLI. Without a local latexmk, the TeX Live Docker image runs it.
#   make build                       build the PDF
#   make build IMAGE=overfull:dev    use another image
#   make cite ARGS=10.1145/3442188.3445922   add a verified reference
#   make check ARGS=--json           pass options to the command
# Run `make help` for all targets.

JOB    ?= $(shell sed -n 's/^jobname: *\([^ #]*\).*/\1/p' overfull.yml)
IMAGE  ?= $(or $(OVERFULL_IMAGE),texlive/texlive:latest)
BASE   ?= origin/main
PAGES  ?= 1-3
ARGS   ?=
RULE   ?=

# Run as your own user so build files are not owned by root.
DOCKER   := docker run --rm -t -u "$(shell id -u):$(shell id -g)" -e HOME=/tmp \
            -v "$(CURDIR):/work" -w /work $(IMAGE)

RUN_OVERFULL = overfull

# latexmk directly, for the targets that need its options (watch, clean, arxiv).
ifneq ($(shell command -v latexmk 2>/dev/null),)
  RUN_LATEXMK = latexmk
else
  RUN_LATEXMK = $(DOCKER) latexmk
endif

.DEFAULT_GOAL := help
.PHONY: help build arxiv watch check cite explain doctor pages diff clean

help: ## Show this help
	@awk 'BEGIN{FS=":.*## "} /^[a-z-]+:.*## /{printf "  make %-8s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build the PDF (overfull build)
	$(RUN_OVERFULL) build $(ARGS)

arxiv: ## Build with pdfLaTeX for arXiv (paper-arxiv.pdf; paper.pdf stays)
	$(RUN_LATEXMK) -pdf -jobname=$(JOB)-arxiv

watch: ## Rebuild the PDF on every save
	$(RUN_LATEXMK) -pvc -view=none

check: ## Preflight: build log, PDF, references, accessibility
	$(RUN_OVERFULL) check $(ARGS)

cite: ## Add a verified reference: make cite ARGS=<doi | arXiv:id | "title">
	$(RUN_OVERFULL) cite $(ARGS)

explain: ## Explain a check rule: make explain RULE=overfull-box
	$(RUN_OVERFULL) explain $(RULE)

doctor: ## Show what is installed and what can build
	$(RUN_OVERFULL) doctor

pages: ## Render pages to PNG for review, e.g. make pages PAGES=4-6
	$(RUN_OVERFULL) pages $(PAGES)

diff: ## PDF with changes against BASE (default origin/main)
	$(RUN_OVERFULL) diff --base $(BASE)

clean: ## Remove build files (keeps the PDF)
	$(RUN_LATEXMK) -c
