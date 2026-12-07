PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin

.PHONY: all rust gui bridge test test-rust test-integration test-vm install only-install install-gui install-bridge uninstall clean help

# Runtime 100% Rust (v0.8.17): GUI GTK4 + cliente + bridge no workspace Cargo.
all: rust

rust:
	cargo build --release

gui: rust

bridge: rust

test:
	cargo test

# Testes de integração contra target/release (entrypoint + serial PTY + stdio).
test-rust: rust
	cargo test
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" bash tests/test_entrypoint.sh
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" python3 tests/test_serial_direct.py
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" bash tests/test_stdio.sh

test-integration: test-rust

test-vm: rust
	python3 tests/test_vm_reboot.py

# make install — build release e instala os 3 binários.
# O build roda como usuário (target/ não vira root); só a cópia usa sudo.
install: all
	$(MAKE) only-install

# make only-install — instala o que já está em target/release, sem rebuild.
only-install:
	$(SUDO) install -Dm 0755 target/release/xemonitor      $(BINDIR)/xemonitor
	$(SUDO) install -Dm 0755 target/release/xemonitor-bridge $(BINDIR)/xemonitor-bridge
	$(SUDO) install -Dm 0755 target/release/xemonitor-gui  $(BINDIR)/xemonitor-gui
	@echo "OK: $(BINDIR)/{xemonitor, xemonitor-bridge, xemonitor-gui}"

install-gui: rust
	$(SUDO) install -Dm 0755 target/release/xemonitor-gui $(BINDIR)/xemonitor-gui

install-bridge: rust
	$(SUDO) install -Dm 0755 target/release/xemonitor-bridge $(BINDIR)/xemonitor-bridge

uninstall:
	$(SUDO) rm -f $(BINDIR)/xemonitor $(BINDIR)/xemonitor-bridge $(BINDIR)/xemonitor-gui

clean:
	cargo clean

SUDO ?= $(if $(filter root,$(shell id -un)),,sudo)

help:
	@printf 'make all | rust | gui | bridge | test | test-rust | test-integration | test-vm\n'
	@printf 'make install      = build release + instala os 3 binarios\n'
	@printf 'make only-install = so copia o que ja esta em target/release\n'
	@printf 'make install-gui | install-bridge | uninstall | clean\n'
