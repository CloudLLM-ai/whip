# Makefile
# Modeled on cloudllm-ai/mentisdb's Makefile: same target names and style, plus
# fuzz, package and hook targets. `make clippy` is the gate (pre-push hook, CI).
.PHONY: build release clean fmt fmt-check check check-all clippy-cross test doc doc-open clippy coverage coverage-open \
	fuzz fuzz-build fuzz-replay smoke install install-hooks package package-deb package-rpm package-appimage \
	package-macos package-msi run help tasks

default: help
CARGO_CMD=/usr/bin/env cargo
# cargo-sweep (cargo install cargo-sweep), when installed, deletes whatever an older build
# left in target/ that this build didn't use, so only fresh release artifacts remain.
SWEEP := $(shell command -v cargo-sweep >/dev/null 2>&1 && echo cargo sweep)

# Coverage (skills/whip-engineering.md, "Coverage"). Stable toolchain, the library crates:
# the platform crates are OS glue exercised by the CLI tests and manual runs, and whip-llm's
# `llama` feature (llama.cpp FFI) is exercised by `make smoke` instead (it needs a model).
# Floors only go up.
COVERAGE_PACKAGES=whip-core whip-memory whip-models whip-llm
COVERAGE_GOAL=90
COVERAGE_FLOOR_FUNCTIONS=90
COVERAGE_FLOOR_REGIONS=90
COVERAGE_FLOOR_LINES=90
COVERAGE_DIR=target/coverage

# Fuzzing (skills/rust-fuzzing.md). Nightly-only; never part of build/test/clippy.
FUZZ_SECONDS?=60
FUZZ_TARGET?=prompt_envelope
# Always pass --target: a prebuilt cargo-fuzz (taiki-e/install-action, cargo-binstall)
# is a musl binary and otherwise defaults to x86_64-unknown-linux-musl, where the
# sanitizers refuse static libc and nightly has no std installed.
FUZZ_TRIPLE?=$(shell rustc +nightly -vV 2>/dev/null | sed -n 's/^host: //p')

# Cross-target checks: the macOS and Windows code compiles on any host with these targets
# installed (rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc).
CHECK_TARGETS=x86_64-unknown-linux-gnu aarch64-apple-darwin x86_64-pc-windows-msvc
# MentisDB's TLS stack (ring, aws-lc-sys), cloudllm's native deps and llama.cpp compile C/C++
# for the target, which needs that target's C toolchain and SDK. Cross checks therefore skip
# whip-memory, whip-models and whip-llm and build `whip` without its default features
# (`mentisdb`, `local`); native CI jobs on each OS build everything.
CROSS_FLAGS=--workspace --exclude whip-memory --exclude whip-models --exclude whip-llm --no-default-features

# Lint and docs use the default features: `cuda` and `vulkan` need GPU SDKs, so they are
# never part of `--all-features` style gates.
SMOKE_MODEL?=qwen3.5-0.8b

# ----------------------------------------------------------------------------------------------------------------------
# Targets
# ----------------------------------------------------------------------------------------------------------------------

# Default target (ensures formatting before building)
build: fmt ## Build the workspace in release mode (runs fmt first), then sweep stale artifacts
	$(if $(SWEEP),$(SWEEP) --stamp)
	${CARGO_CMD} build --workspace --release
	$(if $(SWEEP),$(SWEEP) --file)

# Full release process (ensures everything runs in the correct order)
release: fmt check clippy build test doc ## Perform a full release (fmt, check, clippy, build, test, doc)

# Format the code
fmt: ## Format the code using cargo fmt
	${CARGO_CMD} fmt --all

fmt-check: ## Fail if the code is not formatted (CI)
	${CARGO_CMD} fmt --all -- --check

# Check for errors without building
check: ## Run cargo check --release to analyze the code without compiling
	${CARGO_CMD} check --release --workspace --all-targets

check-all: ## cargo check for Linux (everything), then macOS and Windows (no MentisDB, see CROSS_FLAGS)
	${CARGO_CMD} check --workspace --all-targets
	for t in $(filter-out x86_64-unknown-linux-gnu,$(CHECK_TARGETS)); do ${CARGO_CMD} check $(CROSS_FLAGS) --all-targets --target $$t || exit 1; done

clippy-cross: ## clippy (deny warnings) for the macOS and Windows targets from any host
	for t in $(filter-out x86_64-unknown-linux-gnu,$(CHECK_TARGETS)); do ${CARGO_CMD} clippy $(CROSS_FLAGS) --all-targets --target $$t -- -D warnings || exit 1; done

# Strict linter, fails on warnings and suggests fixes
clippy: ## Run fmt, then clippy across the workspace and fail on warnings
	${CARGO_CMD} fmt --all
	${CARGO_CMD} clippy --release --workspace --all-targets -- -D warnings

# Run tests
test: ## Run tests (unit, integration and doctests) using cargo test --release
	${CARGO_CMD} test --release --workspace

# Generate documentation
doc: ## Generate documentation; warnings (missing docs, broken links) fail
	RUSTDOCFLAGS="-D warnings" ${CARGO_CMD} doc --release --workspace --no-deps

doc-open: doc ## Open the generated documentation
	${CARGO_CMD} doc --release --workspace --no-deps --open

# Coverage needs cargo install cargo-llvm-cov and `rustup component add llvm-tools-preview`.
coverage: ## Coverage table (functions, regions, lines) + HTML + JSON for the library crates; fails under the floors
	mkdir -p $(COVERAGE_DIR)
	${CARGO_CMD} llvm-cov clean --workspace
	${CARGO_CMD} llvm-cov --no-report $(addprefix -p ,$(COVERAGE_PACKAGES))
	${CARGO_CMD} llvm-cov report --html --output-dir $(COVERAGE_DIR)
	${CARGO_CMD} llvm-cov report --json --summary-only --output-path $(COVERAGE_DIR)/summary.json
	python3 scripts/coverage_gate.py $(COVERAGE_DIR)/summary.json --goal $(COVERAGE_GOAL) \
		--floor functions=$(COVERAGE_FLOOR_FUNCTIONS) --floor regions=$(COVERAGE_FLOOR_REGIONS) \
		--floor lines=$(COVERAGE_FLOOR_LINES) --toolchain "$$(rustc --version)" --markdown $(COVERAGE_DIR)/summary.md

coverage-open: coverage ## Open the HTML coverage report (macOS)
	open $(COVERAGE_DIR)/html/index.html

# Fuzzing needs `rustup toolchain install nightly` and `cargo install cargo-fuzz`.
fuzz-build: ## Build every fuzz target
	cd fuzz && ${CARGO_CMD} +nightly fuzz build --target $(FUZZ_TRIPLE)

fuzz-replay: ## Replay each committed corpus once (fast regression pass)
	cd fuzz && for t in $$(${CARGO_CMD} +nightly fuzz list); do ${CARGO_CMD} +nightly fuzz run --target $(FUZZ_TRIPLE) $$t corpus/$$t -- -runs=0 || exit 1; done

fuzz: ## Fuzz FUZZ_TARGET (default prompt_envelope) for FUZZ_SECONDS (default 60)
	cd fuzz && ${CARGO_CMD} +nightly fuzz run --target $(FUZZ_TRIPLE) $(FUZZ_TARGET) -- -max_total_time=$(FUZZ_SECONDS)

# Run the helper locally. Release: the local model runs at a fraction of its speed in debug.
run: ## Run whip in stdin mode with the built-in local model (asks before downloading it)
	${CARGO_CMD} run --release -p whip -- --stdin --verbose

smoke: ## Download SMOKE_MODEL (default qwen3.5-0.8b, 537 MiB) and answer two prompts on it
	${CARGO_CMD} run --release -p whip -- models pull $(SMOKE_MODEL)
	printf 'In one sentence, what is Rust?\nopen https://example.com\n' | \
		${CARGO_CMD} run --release -p whip -- --stdin --no-memory --model $(SMOKE_MODEL)

# Install the whip executable locally
install: ## Install whip via cargo install
	${CARGO_CMD} install --path crates/whip --locked

install-hooks: ## Use .githooks/ (pre-push runs `make clippy` and blocks the push if it fails)
	git config core.hooksPath .githooks
	@echo "Git hooks installed from .githooks/"

# Installers (CI builds them on tags; see .github/workflows/release.yml)
package-deb: ## Build a .deb (needs cargo-deb)
	${CARGO_CMD} deb -p whip

package-rpm: build ## Build an .rpm (needs cargo-generate-rpm)
	${CARGO_CMD} generate-rpm -p crates/whip

package-appimage: build ## Build an AppImage (needs appimagetool on PATH)
	scripts/package-appimage.sh

package-macos: ## Build Whip.app, a .dmg and a .pkg (macOS only)
	scripts/package-macos.sh

package-msi: ## Build an .msi (Windows only; needs cargo-wix and the WiX v3 toolset)
	${CARGO_CMD} wix -p whip --nocapture

package: ## Build the installers for the current OS
	@case "$$(uname -s)" in \
		Linux) $(MAKE) package-deb package-rpm package-appimage ;; \
		Darwin) $(MAKE) package-macos ;; \
		*) $(MAKE) package-msi ;; \
	esac

# Clean build artifacts
clean: ## Remove build artifacts using cargo clean
	${CARGO_CMD} clean

# Show all available tasks
help tasks: ## Show this help message
	@echo "Available commands:"
	@grep -E '^[a-zA-Z_-]+:.*##' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*## "}; {printf "\033[36m%-17s\033[0m %s\n", $$1, $$2}'
