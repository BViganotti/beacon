CARGO ?= cargo

.PHONY: build release test test-release fmt check clean bench fuzz e2e coverage studio

build:
	$(CARGO) build --workspace

release:
	$(CARGO) build --workspace --release

test:
	$(CARGO) test --workspace

test-release:
	$(CARGO) test --workspace --release

check:
	$(CARGO) check --workspace --all-targets

fmt:
	$(CARGO) fmt --all

clean:
	$(CARGO) clean

bench:
	$(CARGO) run --release -p beacon-bench

fuzz:
	$(CARGO) run --release -p beacon-fuzz

e2e: release
	python3 tests/e2e/studio.py

coverage:
	$(CARGO) llvm-cov --workspace --summary-only

studio:
	$(CARGO) run --release -p beacon-app
