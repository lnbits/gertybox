.PHONY: build check check-host package
PYTHON ?= python3
TARGET = wasm32-wasip2

build:
	cargo build --locked --release --target $(TARGET)
	cp target/$(TARGET)/release/gertybox.wasm wasm/module.wasm

check:
	cargo fmt --check
	cargo test --locked
	node --check static/app.js

check-host: build
	$(PYTHON) -m pytest -o addopts= -q --confcutdir=dev dev/test_component.py

package: build
	$(PYTHON) dev/package.py
