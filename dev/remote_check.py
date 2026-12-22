"""Optional Linux labgrid coordinator test with a synthetic PTY and loopback ser2net."""

import asyncio
import os
import pty
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from control_check import exercise


def remote(board):
    folder = Path(os.environ["TZNPROBE_HOME"])
    master, slave = pty.openpty()
    server = shutil.which("ser2net")
    assert server
    wrapper = folder / "ser2net"
    wrapper.write_text(
        """#!/usr/bin/env python3
import os,sys
args=sys.argv[1:]
assert len([a for a in args if '),tcp,' in a])==1
os.execv(os.environ['REAL_SERVER'],
         ['ser2net']+[a.replace('),tcp,','),tcp,127.0.0.1,') for a in args])
"""
    )
    wrapper.chmod(0o700)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        endpoint = f"127.0.0.1:{sock.getsockname()[1]}"
    env = {
        **os.environ,
        "LG_COORDINATOR": endpoint,
        "REAL_SERVER": server,
        "PATH": str(folder) + ":" + os.environ["PATH"],
    }
    procs = []

    def start(*args):
        procs.append(subprocess.Popen(args, env=env, cwd=folder, stdout=subprocess.DEVNULL))

    def run(*args):
        return subprocess.check_output(args, env=env, cwd=folder, timeout=15)

    def client(*args):
        return run("labgrid-client", "-x", endpoint, "-p", "dut", *args)

    try:
        (folder / "export.yaml").write_bytes(
            run("tznprobe", "labgrid", "export", "dut", "--exporter", os.ttyname(slave))
        )
        (folder / "client.yaml").write_bytes(
            run("tznprobe", "labgrid", "export", "dut", "--remote")
        )
        start("labgrid-coordinator", "-l", endpoint)
        time.sleep(1)
        start(
            "labgrid-exporter",
            "-c",
            endpoint,
            "-n",
            "lab",
            "--hostname",
            "127.0.0.1",
            "export.yaml",
        )
        for _ in range(10):
            if b"lab/dut/NetworkSerialPort" in client("resources"):
                break
            time.sleep(0.4)
        else:
            raise RuntimeError("missing exported port")
        client("create")
        client("add-match", "lab/dut/*")
        client("acquire")
        try:
            start(
                sys.executable,
                "-c",
                """from labgrid import Environment
t=Environment("client.yaml").get_target("main")
s=t.get_driver("SerialDriver")
s.write(b"test")
assert s.read(size=4,timeout=5)==b"pong"
t.cleanup()""",
            )
            assert select.select([master], [], [], 12)[0]
            assert os.read(master, 4) == b"test"
            os.write(master, b"pong")
            assert procs[-1].wait(timeout=10) == 0
        finally:
            client("release")
        assert not board.frames
        print("labgrid coordinator, exporter, client, reservation and serial round trip passed")
    finally:
        for proc in reversed(procs):
            proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(exercise(Path(directory), remote))
