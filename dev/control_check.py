"""Loopback-only fixture simulator using temporary profiles and fresh PSKs."""

import asyncio
import os
import ssl
import struct
import subprocess
import tempfile
from pathlib import Path

import wireless
from agent_check import check as check_agent
from agent_check import invoke


class Board:
    def __init__(self):
        self.frames = []
        self.last = 0
        self.levels = 0
        self.lease = bytes(16)
        self.lost = False

    def reply(self, data):
        magic, channel, op, reserved, rev, ident, owner, discharge, setup, sample = struct.unpack(
            "<3sBBBIQ16sHHH", data[:40]
        )
        assert magic == b"TP2" and channel == 1 and reserved <= 15
        code = 0
        if op:
            assert rev == 42
            self.frames.append(op)
            if self.lease != bytes(16) and self.lease != owner:
                code = 13
            elif op == 13:
                self.lease = owner
            elif op == 15:
                self.lease = bytes(16)
            elif op == 14:
                assert self.lease == owner
            else:
                assert (
                    int.from_bytes(data[40:48], "little") == self.last and reserved == self.levels
                )
                assert ident > self.last
                self.last = ident
                if op == 10:
                    assert (discharge, setup, sample) == (1000, 100, 3000)
                if op in (1, 3, 10):
                    self.levels |= 4
                elif op == 2:
                    self.levels &= ~4
                elif op == 4:
                    assert sample == 10000
                    self.levels |= 8
                elif op == 5:
                    self.levels &= ~8
                elif op == 6:
                    self.levels |= 1
                elif op == 7:
                    self.levels &= ~1
                elif op == 9:
                    self.lost = True
                    return None
                elif op not in (6, 7, 8):
                    raise AssertionError(op)
        return (
            struct.pack(
                "<3sBIQI8BQ",
                b"TP2",
                code,
                42,
                self.last,
                0,
                1,
                2,
                1,
                3,
                2,
                self.levels,
                int(any(self.lease)),
                1,
                self.last,
            )
            + data[48:]
        )

    async def client(self, reader, writer):
        try:
            reply = self.reply(await asyncio.wait_for(reader.readexactly(56), 3))
            if reply is not None:
                writer.write(reply[:5])
                await writer.drain()
                await asyncio.sleep(0.005)
                writer.write(reply[5:])
                await writer.drain()
        finally:
            writer.close()


def checks(board):
    assert invoke("target", "capabilities", "dut")["state"]["observed"] is None
    assert invoke("recovery", "enter", "dut", "--preview")["pins"] == [12, 13]
    assert not board.frames
    for cmd in (
        "power off",
        "recovery assert",
        "power on",
        "recovery release",
        "power cycle",
        "recovery enter",
        "reset",
    ):
        result = invoke(*cmd.split(), "dut", "--yes")
        assert result["state"]["outcome"] == "completed"
    p = subprocess.run(
        ["tznprobe", "button", "press", "dut", "--yes", "--json"], timeout=10, capture_output=True
    )
    assert p.returncode == 4 and b'"outcome":"unknown"' in p.stderr
    assert board.lost and board.frames == [2, 4, 1, 5, 3, 10, 8, 9]
    plan = Path(os.environ["TZNPROBE_HOME"]) / "recovery.toml"
    plan.write_text('target="dut"\n[[steps]]\naction="control"\noperation={action="enter"}\n')
    preview = invoke("workflow", "run", plan, "--preview")
    assert preview["control"]["pins"] == [12, 13] and len(board.frames) == 8
    outcome = invoke("workflow", "run", plan, "--yes")
    assert outcome["control"]["outcome"] == "completed" and board.frames[-1] == 10
    plan.write_text(plan.read_text() + '[[steps]]\naction="reset"\n')
    invalid = subprocess.run(
        ["tznprobe", "workflow", "run", plan, "--yes"], timeout=5, capture_output=True
    )
    assert invalid.returncode and len(board.frames) == 9
    with subprocess.Popen(["tznprobe", "agent", "mcp"], stdin=-1, stdout=-1, text=True) as server:
        try:
            check_agent(server, controls=True)
        finally:
            server.stdin.close()
            if server.poll() is None:
                server.terminate()
    assert len(board.frames) == 10 and board.frames[-1] == 2
    print("MCP physical preview, denied supply and once-only control passed")
    print("TP2 controls, strap sequencing, split responses and lost reply passed")


async def exercise(folder, check=checks):
    os.environ["TZNPROBE_HOME"] = str(folder / "profiles")
    key = os.urandom(32)
    wireless.activate_keys(
        wireless.stage_keys(folder / "keys", [*[os.urandom(32) for _ in range(4)], key])
    )
    (folder / "keys/profile.toml").write_text('version=1\nalias="fixture"\nserial="fixture"\n')
    invoke("--host", "127.0.0.1", "--keys", folder / "keys", "import", "--alias", "fixture")
    spec = invoke("target", "example")["toml"]
    spec = (
        spec.replace("schema = 1", "schema = 2")
        .replace("linux-board", "dut")
        .replace('"bench"', '"fixture"')
        .replace("uart = 0", "uart = 1")
        .replace("= false", "= true")
    )
    path = folder / "dut.toml"
    path.write_text(
        spec
        + """
supply_connected = true
recovery_connected = true
[recovery]
method = "cold_boot"
discharge_ms = 1000
setup_ms = 100
sample_ms = 3000
"""
    )
    invoke("target", "import", path)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.maximum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_ciphers(wireless.CIPHER)
    ctx.set_psk_server_callback(lambda name: key if name == "probe" else b"")
    board = Board()
    async with await asyncio.start_server(board.client, "127.0.0.1", 4200, ssl=ctx):
        await asyncio.to_thread(check, board)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(exercise(Path(directory)))
