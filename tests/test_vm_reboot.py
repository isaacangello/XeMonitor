#!/usr/bin/env python3
"""Teste real de boot/reboot em VM Debian, sem hardware e sem alterar o host.

O bridge usa --fake-scan e uma unit systemd-user exclusiva. A imagem base fica
em /tmp/opencode; disco overlay, chave SSH, cloud-init e VM são descartáveis.
"""
from __future__ import annotations

import argparse
import os
import pathlib
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
CACHE = pathlib.Path("/tmp/opencode/xemonitor-vm")
IMAGE_URL = "https://cloud.debian.org/images/cloud/bookworm/latest/debian-12-genericcloud-amd64.qcow2"
SSH_OPTS = [
    "-o", "BatchMode=yes",
    "-o", "StrictHostKeyChecking=no",
    "-o", "UserKnownHostsFile=/dev/null",
    "-o", "ConnectTimeout=3",
    "-o", "LogLevel=ERROR",
]


def run(args: list[str], **kwargs) -> subprocess.CompletedProcess:
    kwargs.setdefault("check", True)
    return subprocess.run(args, **kwargs)


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Vm:
    def __init__(self, work: pathlib.Path, port: int):
        self.work = work
        self.port = port
        self.process: subprocess.Popen | None = None
        self.key = work / "id_ed25519"

    def ssh(self, command: str, timeout: int = 30, check: bool = True) -> subprocess.CompletedProcess:
        result = run([
            "ssh", *SSH_OPTS, "-i", str(self.key), "-p", str(self.port),
            f"xem@127.0.0.1", command,
        ], text=True, capture_output=True, timeout=timeout, check=False)
        if check and result.returncode != 0:
            raise RuntimeError(f"SSH comando falhou ({result.returncode}): {command}\n{result.stdout}{result.stderr}")
        return result

    def scp(self, source: pathlib.Path, destination: str) -> None:
        run([
            "scp", *SSH_OPTS, "-i", str(self.key), "-P", str(self.port),
            str(source), f"xem@127.0.0.1:{destination}",
        ], timeout=30, capture_output=True)

    def wait_ssh(self, old_boot_id: str | None = None, timeout: int = 180) -> str:
        deadline = time.monotonic() + timeout
        last_error = ""
        while time.monotonic() < deadline:
            try:
                result = self.ssh("cat /proc/sys/kernel/random/boot_id", timeout=8)
                boot_id = result.stdout.strip()
                if boot_id and boot_id != old_boot_id:
                    return boot_id
            except (RuntimeError, subprocess.TimeoutExpired) as exc:
                last_error = str(exc)
            time.sleep(2)
        raise RuntimeError(f"VM não respondeu via SSH: {last_error}")


def wait_bridge(vm: Vm, timeout: int = 90) -> None:
    command = r"""python3 - <<'PY'
import socket, urllib.request
s = socket.create_connection(('127.0.0.1', 19000), 2)
s.settimeout(3)
data = b''
while b'TEST' not in data:
    data += s.recv(128)
s.close()
assert urllib.request.urlopen('http://127.0.0.1:19001/health', timeout=2).read() == b'OK'
PY"""
    deadline = time.monotonic() + timeout
    output = ""
    while time.monotonic() < deadline:
        result = vm.ssh(command, timeout=12, check=False)
        output = result.stdout + result.stderr
        if result.returncode == 0:
            return
        time.sleep(2)
    raise AssertionError(f"bridge não ficou pronto após boot:\n{output}")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--image", type=pathlib.Path, help="imagem cloud qcow2 já baixada")
    args = parser.parse_args()
    for tool in ("qemu-system-x86_64", "qemu-img", "genisoimage", "ssh", "scp"):
        if not shutil.which(tool):
            raise SystemExit(f"dependência ausente: {tool}")
    # XEMONITOR_TEST_BIN_DIR permite testar binários alternativos (ex.: build
    # Rust em target/release); default: zig-out/bin.
    bin_root = pathlib.Path(os.environ.get("XEMONITOR_TEST_BIN_DIR", ROOT / "zig-out/bin"))
    client_bin = bin_root / "xemonitor"
    bridge_bin = bin_root / "bridge"
    if not bridge_bin.exists():
        bridge_bin = bin_root / "xemonitor-bridge"
    for binary in (client_bin, bridge_bin):
        if not binary.exists():
            raise SystemExit("Compile antes: zig build (ou cargo build --release)")

    CACHE.mkdir(parents=True, exist_ok=True)
    base = args.image or CACHE / "debian-12-genericcloud-amd64.qcow2"
    if not base.exists():
        print(f"[VM] baixando {IMAGE_URL}", flush=True)
        partial = base.with_suffix(".download")
        with urllib.request.urlopen(IMAGE_URL, timeout=60) as response, partial.open("wb") as output:
            shutil.copyfileobj(response, output)
        partial.replace(base)

    with tempfile.TemporaryDirectory(prefix="reboot.", dir=CACHE) as tmp:
        work = pathlib.Path(tmp)
        overlay = work / "disk.qcow2"
        run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(overlay), "4G"])
        run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(work / "id_ed25519")])
        public_key = (work / "id_ed25519.pub").read_text().strip()
        (work / "user-data").write_text(f"""#cloud-config
hostname: xemonitor-reboot
users:
  - name: xem
    shell: /bin/bash
    groups: [sudo, dialout]
    sudo: ALL=(ALL) NOPASSWD:ALL
    lock_passwd: true
    ssh_authorized_keys:
      - {public_key}
runcmd:
  - [loginctl, enable-linger, xem]
""")
        (work / "meta-data").write_text("instance-id: xemonitor-reboot\nlocal-hostname: xemonitor-reboot\n")
        run(["genisoimage", "-quiet", "-output", str(work / "seed.iso"), "-volid", "cidata",
             "-joliet", "-rock", str(work / "user-data"), str(work / "meta-data")])

        vm = Vm(work, free_port())
        serial_log = (work / "serial.log").open("wb")
        vm.process = subprocess.Popen([
            "qemu-system-x86_64", "-machine", "accel=kvm", "-cpu", "host", "-smp", "2", "-m", "1024",
            "-display", "none", "-serial", "file:" + str(work / "console.log"),
            "-drive", f"file={overlay},if=virtio,format=qcow2",
            "-drive", f"file={work / 'seed.iso'},media=cdrom,readonly=on",
            "-netdev", f"user,id=net0,hostfwd=tcp:127.0.0.1:{vm.port}-:22",
            "-device", "virtio-net-pci,netdev=net0",
        ], stdout=serial_log, stderr=subprocess.STDOUT)
        try:
            print("[VM] aguardando primeiro boot", flush=True)
            first_boot = vm.wait_ssh()
            vm.ssh("mkdir -p /home/xem/bin /home/xem/config")
            for name in ("run_xemonitor", "run_xemonitor.sh", "status_xemonitor.sh", "stop_xemonitor.sh", "xemonitor-autostart"):
                vm.scp(ROOT / name, f"/home/xem/bin/{name}")
            vm.scp(client_bin, "/home/xem/bin/xemonitor")
            vm.scp(bridge_bin, "/home/xem/bin/xemonitor-bridge")
            vm.ssh("chmod +x /home/xem/bin/*")
            env = ("XEMONITOR_BIN_DIR=/home/xem/bin XEMONITOR_CONFIG_DIR=/home/xem/config "
                   "XEMONITOR_UNIT_NAME=xemonitor-bridge XEMONITOR_TCP_PORT=19000 XEMONITOR_HTTP_PORT=19001")
            started = vm.ssh(f"env {env} /home/xem/bin/run_xemonitor start --source tcp --fake-scan 100 --bridge-only", timeout=60, check=False)
            if started.returncode != 0:
                diagnostics = vm.ssh("systemctl --user status xemonitor-bridge --no-pager; journalctl --user -u xemonitor-bridge --no-pager -n 60", check=False)
                raise AssertionError(f"entrypoint falhou na VM:\n{started.stdout}{started.stderr}\n{diagnostics.stdout}{diagnostics.stderr}")
            vm.ssh("systemctl --user is-active --quiet xemonitor-bridge && systemctl --user is-enabled --quiet xemonitor-bridge")
            wait_bridge(vm)
            print("[VM] bridge íntegro no primeiro boot; reiniciando", flush=True)
            vm.ssh("sudo /sbin/reboot", check=False)
            second_boot = vm.wait_ssh(old_boot_id=first_boot)
            assert second_boot != first_boot
            wait_bridge(vm)
            vm.ssh("systemctl --user is-active --quiet xemonitor-bridge && systemctl --user is-enabled --quiet xemonitor-bridge")
            conflict = vm.ssh("systemctl is-active --quiet xemonitor-bridge", check=False)
            assert conflict.returncode != 0, "unit de sistema inesperada ativa após reboot"
            persisted = vm.ssh("cat /home/xem/config/xemonitor-gui.conf").stdout
            assert "source_mode=tcp" in persisted
            assert "server_mode=systemd-user" in persisted
            assert "fake_scan_ms=100" in persisted

            print("[VM] user sobreviveu ao reboot; alternando para system", flush=True)
            vm.ssh(f"env {env} /home/xem/bin/run_xemonitor start --system --bridge-only", timeout=60)
            vm.ssh("systemctl is-active --quiet xemonitor-bridge && systemctl is-enabled --quiet xemonitor-bridge")
            user_conflict = vm.ssh("systemctl --user is-active --quiet xemonitor-bridge", check=False)
            assert user_conflict.returncode != 0, "unit de usuário continuou ativa no modo system"
            first_system_boot = vm.ssh("cat /proc/sys/kernel/random/boot_id").stdout.strip()
            vm.ssh("sudo /sbin/reboot", check=False)
            vm.wait_ssh(old_boot_id=first_system_boot)
            wait_bridge(vm)
            vm.ssh("systemctl is-active --quiet xemonitor-bridge && systemctl is-enabled --quiet xemonitor-bridge")
            user_conflict = vm.ssh("systemctl --user is-active --quiet xemonitor-bridge", check=False)
            assert user_conflict.returncode != 0, "unit de usuário disputou o modo system após reboot"
            persisted = vm.ssh("cat /home/xem/config/xemonitor-gui.conf").stdout
            assert "server_mode=systemd-system" in persisted
            # Autostart pós-boot não pode exigir sudo quando a unit system já está ativa.
            vm.ssh("mkdir -p /home/xem/no-sudo; printf '#!/bin/sh\\nexit 99\\n' > /home/xem/no-sudo/sudo; chmod +x /home/xem/no-sudo/sudo")
            vm.ssh(f"env PATH=/home/xem/no-sudo:/usr/local/bin:/usr/bin:/bin {env} /home/xem/bin/run_xemonitor start --bridge-only", timeout=60)

            print("[VM] system sobreviveu ao reboot e login não exigiu sudo; retornando a user", flush=True)
            vm.ssh(f"env {env} /home/xem/bin/run_xemonitor start --user --bridge-only", timeout=60)
            returned_user = vm.ssh("systemctl --user is-active xemonitor-bridge; systemctl --user is-enabled xemonitor-bridge", check=False)
            if returned_user.returncode != 0:
                diagnostics = vm.ssh("systemctl --user status xemonitor-bridge --no-pager; systemctl status xemonitor-bridge --no-pager; journalctl --user -u xemonitor-bridge --no-pager -n 40", check=False)
                raise AssertionError(f"retorno a user falhou:\n{returned_user.stdout}{returned_user.stderr}\n{diagnostics.stdout}{diagnostics.stderr}")
            wait_bridge(vm)
            system_conflict = vm.ssh("systemctl is-active --quiet xemonitor-bridge", check=False)
            assert system_conflict.returncode != 0, "unit de sistema continuou ativa após retornar a user"
            print("[OK] VM: TCP/fake scan, exclusão user/system e autostart real após 2 reboots")
        finally:
            if vm.process is not None:
                vm.process.terminate()
                try:
                    vm.process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    vm.process.kill()
                    vm.process.wait()
            serial_log.close()


if __name__ == "__main__":
    main()
