"""Synthetic fixtures for physical controls. Never open any real target."""

import asyncio
import os
import ssl
import subprocess
import sys
from pathlib import Path

import agent_check
import wireless


def run_checks():
    home = Path(os.environ["TZNPROBE_HOME"])
    spec = agent_check.invoke("target", "example")["toml"].replace(
        'probe = "bench"', 'probe = "fixture"'
    )
    target = home / "buttons.toml"
    target.write_text(spec.replace("linux-board", "buttons").replace("= false", "= true"))
    agent_check.invoke("target", "import", target)
    args = ["--via", "wifi", "workflow"]
    for action in ["reset", "power-button"]:
        command = [*args, "pulse", "buttons", action]
        assert agent_check.invoke(*command, "--preview")["via"] == "Wifi"
        assert agent_check.invoke(*command, "--yes")["completed"] == 1
    stalled = subprocess.run(
        ["tznprobe", *args, "pulse", "buttons", "reset", "--yes"], capture_output=True, timeout=10
    )
    assert stalled.returncode and b'"pulse":"unknown"' in stalled.stdout
    refused = subprocess.run(
        ["tznprobe", *args, "pulse", "host", "reset", "--yes"], capture_output=True, timeout=5
    )
    assert refused.returncode and b"fixture" in refused.stderr
    file = home / "run.toml"
    spec = """target = "host"
[[steps]]
action = "send"
text = "running login: done"
[[steps]]
action = "ready"
seconds = 2
[[steps]]
action = "expect"
text = "done"
seconds = 2
"""
    file.write_text(spec)
    command = [*args, "run", file, "--yes"]
    result = agent_check.invoke(*command)
    assert result["completed"] == 3 and result["recording"] and not result["error"]
    assert agent_check.invoke("--private", *command)["recording"] is None
    guide = Path("user-docs/automation.html").read_text()
    example = guide.split("<pre data-copy><code>def test_target_ready():")[1].split("</code>")[0]
    (home / "test_ready.py").write_text("def test_target_ready():" + example + "\n")
    (home / "check.toml").write_text(spec)
    subprocess.run(
        [sys.executable, "-m", "pytest", "-q", "test_ready.py"],
        cwd=home,
        timeout=15,
        check=True,
    )
    file.write_text(spec.replace("running", "Oops:"))
    result = subprocess.run(["tznprobe", *command], capture_output=True, timeout=6)
    assert result.returncode and b"target fault" in result.stdout
    print("Workflow passed, including same-block markers, private mode and fault stop")


async def exercise(key):
    frames = []
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.maximum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_ciphers(wireless.CIPHER)
    ctx.set_psk_server_callback(lambda name: key if name == "probe" else b"")

    async def control(reader, writer):
        frames.append(await asyncio.wait_for(reader.readexactly(4), 3))
        if len(frames) == 3:
            await asyncio.sleep(7)
            writer.close()
            return
        writer.write(bytes([0]))
        await writer.drain()
        writer.close()

    async with await asyncio.start_server(control, "127.0.0.1", 4200, ssl=ctx):
        await asyncio.to_thread(run_checks)
    assert frames == [b"TP1\x00", b"TP1\x01", b"TP1\x00"]
    print("Authenticated control and pulse frame isolation passed")
