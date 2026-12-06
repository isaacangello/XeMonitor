PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
RELEASE = -Doptimize=ReleaseSafe
SUDO ?= $(if $(filter root,$(shell id -un)),,sudo)

.PHONY: all xemonitor gui bridge rust test test-rust test-integration test-vm install only-install install-gui install-bridge uninstall clean help

all: xemonitor gui bridge

xemonitor:
	zig build $(RELEASE)

gui:
	zig build gui $(RELEASE)

bridge:
	zig build bridge $(RELEASE)

# ---- Rust (migração: bridge + cliente; GUI Zig permanece) ----
rust:
	cargo build --release

test:
	zig build test
	zig build test-bridge

# Mesmos testes de integração contra os binários Rust (target/release).
test-rust: rust
	cargo test
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" bash tests/test_entrypoint.sh
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" python3 tests/test_serial_direct.py
	XEMONITOR_TEST_BIN_DIR="$(CURDIR)/target/release" bash tests/test_stdio.sh

test-integration: xemonitor bridge
	bash tests/test_entrypoint.sh
	python3 tests/test_serial_direct.py

test-vm: xemonitor bridge
	python3 tests/test_vm_reboot.py

# make install — reconstrói ReleaseSafe e então instala os 3 binários.
# O build roda como usuário (zig-out/cache nao viram root); só a cópia usa sudo.
install: all
	$(MAKE) only-install

# make only-install — instala o que já está em zig-out/bin, sem rebuild.
only-install:
	$(SUDO) install -Dm 0755 zig-out/bin/xemonitor     $(BINDIR)/xemonitor
	$(SUDO) install -Dm 0755 zig-out/bin/bridge        $(BINDIR)/xemonitor-bridge
	$(SUDO) install -Dm 0755 zig-out/bin/xemonitor-gui $(BINDIR)/xemonitor-gui
	@echo "OK: $(BINDIR)/{xemonitor, xemonitor-bridge, xemonitor-gui}"

install-gui: gui
	$(SUDO) install -Dm 0755 zig-out/bin/xemonitor-gui $(BINDIR)/xemonitor-gui

install-bridge: bridge
	$(SUDO) install -Dm 0755 zig-out/bin/bridge $(BINDIR)/xemonitor-bridge

uninstall:
	$(SUDO) rm -f $(BINDIR)/xemonitor $(BINDIR)/xemonitor-bridge $(BINDIR)/xemonitor-gui

clean:
	rm -rf zig-out .zig-cache target

help:
	@printf 'make all | xemonitor | gui | bridge | rust | test | test-rust | test-integration | test-vm\n'
	@printf 'make install      = build ReleaseSafe + instala os 3 binarios\n'
	@printf 'make only-install = so copia o que ja esta em zig-out/bin\n'
	@printf 'make install-gui | install-bridge | uninstall | clean\n'