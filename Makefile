.PHONY: setup test test-rust test-py test-js lint run-rust run-analyst run-web profile build

setup:
	cd analyst && python3 -m venv .venv && .venv/bin/pip install -e '.[dev]'
	cd frontend && npm install

test: test-rust test-py test-js

test-rust:
	cd rust && cargo test --workspace

test-py:
	cd analyst && .venv/bin/pytest

test-js:
	cd frontend && npx vitest run

lint:
	cd rust && cargo fmt --all --check && cargo clippy --all-targets -- -D warnings

run-rust:
	cd rust && cargo run --release -p sentinel-server -- --simulate

run-analyst:
	cd analyst && .venv/bin/python -m analyst

run-web:
	cd frontend && npm run dev

profile:
	cd rust && cargo run --release -p ml-core --example profile

build:
	cd rust && cargo build --release
	cd frontend && npm run build
