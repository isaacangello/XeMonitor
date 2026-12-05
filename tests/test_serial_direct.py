#!/usr/bin/env python3
"""Testa o mesmo entrypoint no modo serial direto usando um PTY e injetor none."""
import os
import pathlib
import pty
import subprocess
import tempfile
import time

root = pathlib.Path(__file__).resolve().parent.parent
# XEMONITOR_TEST_BIN_DIR permite testar binários alternativos (ex.: build Rust
# em target/release); default: zig-out/bin.
bin_root = pathlib.Path(os.environ.get("XEMONITOR_TEST_BIN_DIR", root / "zig-out/bin"))
client_bin = bin_root / "xemonitor"
if not client_bin.exists():
    raise SystemExit("Compile antes: zig build (ou cargo build --release)")

with tempfile.TemporaryDirectory(prefix="xemonitor-serial.", dir="/tmp/opencode") as tmp:
    tmp_path = pathlib.Path(tmp)
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "xemonitor").symlink_to(client_bin)
    master, slave = pty.openpty()
    slave_name = os.ttyname(slave)
    env = os.environ.copy()
    env.update({
        "XEMONITOR_BIN_DIR": str(bin_dir),
        "XEMONITOR_CONFIG_DIR": str(tmp_path / "config"),
        "XEMONITOR_USER_UNIT_DIR": str(tmp_path / "units"),
        # Serial direta não consulta nem altera a unit real.
        "XEMONITOR_UNIT_NAME": f"xemonitor-serial-test-{os.getpid()}",
    })
    log = open(tmp_path / "client.log", "w+")
    proc = subprocess.Popen([
        str(root / "run_xemonitor"), "start", "--source", "serial",
        "--device", slave_name, "--no-gui", "--inject", "none",
    ], env=env, stdout=log, stderr=subprocess.STDOUT)
    try:
        time.sleep(0.7)  # inclui os 200 ms obrigatórios de DTR/RTS
        os.write(master, b"7898773920105\r\n")
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            log.flush()
            log.seek(0)
            content = log.read()
            if "injected '7898773920105'" in content:
                break
            if proc.poll() is not None:
                raise AssertionError(f"cliente terminou ({proc.returncode}):\n{content}")
            time.sleep(0.1)
        else:
            raise AssertionError(f"scan direto não recebido:\n{content}")
        config = (tmp_path / "config/xemonitor-gui.conf").read_text()
        assert "source_mode=serial" in config
        assert f"serial_device={slave_name}" in config
        print("[OK] entrypoint + serial direta PTY + DTR/RTS + injetor none")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            proc.kill(); proc.wait()
        log.close()
        os.close(master)
        os.close(slave)
