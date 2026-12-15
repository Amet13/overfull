# Overfull monorepo — developer tasks. Template users: see templates/<name>/Makefile.
SHELL := /usr/bin/env bash
.DEFAULT_GOAL := help

.PHONY: install build test lint typecheck corpus templates site help

install: ## Install dependencies
	pnpm install

build: ## Build the overfull executable
	cargo build --release --locked

test: ## Unit tests
	pnpm test

lint: ## Biome + markdownlint
	pnpm lint

typecheck: ## Type-check the website
	pnpm typecheck

corpus: ## Recompile every corpus case and verify its rules
	node scripts/corpus.mjs --verify

templates: ## Sync skills and agent files into templates
	pnpm templates:sync

site: ## Build the website
	bash scripts/build-wasm.sh && pnpm --filter site build

help: ## Show targets
	@awk 'BEGIN {FS = ":.*##"} /^[a-zA-Z_-]+:.*##/ { printf "  %-12s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)
