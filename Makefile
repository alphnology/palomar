# Common Palomar tasks. Each target wraps the commands documented in README.md
# and CONTRIBUTING.md; scripts/preflight.sh stays the single source of CI checks.

CARGO ?= cargo
NPM ?= npm
PORT ?= 4590
ARGS ?=

.DEFAULT_GOAL := help

.PHONY: help
help: ## List the available targets
	@awk 'BEGIN {FS = ":.*## "} /^[a-z][a-z-]*:.*## / {printf "  %-14s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

ui/node_modules: ui/package-lock.json
	$(NPM) ci --prefix ui
	@touch $@

.PHONY: deps
deps: ui/node_modules ## Install the frontend dependencies (npm ci)

.PHONY: ui
ui: ui/node_modules ## Build the portal and simulator bundle into ui/dist
	$(NPM) run build --prefix ui

.PHONY: build
build: ui ## Build a debug server with the UI embedded
	$(CARGO) build --locked --features embed-ui

.PHONY: release
release: ## Build the distribution binary (target/release/palomar)
	sh scripts/build.sh

.PHONY: run
run: build ## Run Palomar with the UI on PORT (pass more flags with ARGS=...)
	PALOMAR_PORT=$(PORT) ./target/debug/palomar $(ARGS)

.PHONY: dev
dev: ui/node_modules ## Hot-reload UI; run `cargo run --locked` in another terminal
	$(NPM) run dev --prefix ui

.PHONY: test
test: ui/node_modules ## Run the Rust and UI unit tests
	$(CARGO) test --workspace --locked
	$(NPM) test --prefix ui

.PHONY: test-net
test-net: ## Run the loopback network tests (need local socket access)
	$(CARGO) test --locked --test http_transport --test media_links -- --ignored

.PHONY: test-browser
test-browser: ui ## Run the Playwright browser tests against the built UI
	$(NPM) run test:browser --prefix ui

.PHONY: fmt
fmt: ui/node_modules ## Format Rust and UI code
	$(CARGO) fmt --all
	$(NPM) run format --prefix ui

.PHONY: lint
lint: ui/node_modules ## Check formatting, strict Clippy and UI types
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(NPM) run format:check --prefix ui
	$(NPM) run typecheck --prefix ui

.PHONY: check
check: ui/node_modules ## Run the full CI preflight, including the UI
	PALOMAR_CHECK_UI=1 sh scripts/preflight.sh

.PHONY: deny
deny: ## Check dependency licenses and advisories (needs cargo-deny)
	$(CARGO) deny check

.PHONY: screenshots
screenshots: build ## Recapture the README screenshots into assets/screenshots (uses port 4590)
	node scripts/screenshots.mjs

.PHONY: docker
docker: ## Build the container image as palomar:local
	docker build --tag palomar:local .

.PHONY: clean
clean: ## Remove build output (target/ and ui/dist)
	$(CARGO) clean
	rm -rf ui/dist
