.PHONY: build fast check test lint test-extension

build:
	cargo build --release --locked

fast:
	cargo build --profile fast --locked

check:
	cargo check --workspace --all-targets --locked

test:
	cargo test --workspace --locked

lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings

test-extension:
	node --test --test-timeout=30000 test/background.test.mjs test/strip_cases.test.mjs
