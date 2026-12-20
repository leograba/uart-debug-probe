"""Exercise the installed stdio MCP server against synthetic recordings only."""

import json
import os
import pty
import select
import sqlite3
import subprocess
import tempfile
import time
from pathlib import Path


def invoke(*args):
    if args[:2] == ("agent", "decide"):
        master, slave = pty.openpty()
        try:
            os.write(master, (args[-1] + "\n").encode())
            return json.loads(
                subprocess.check_output(["tznprobe", *args], stdin=slave, stderr=-3, timeout=5)
            )
        finally:
            os.close(master)
            os.close(slave)
    return json.loads(subprocess.check_output(["tznprobe", *args, "--json"], timeout=5))


def fixture():
    invoke("history", "list")
    with sqlite3.connect(Path(os.environ["TZNPROBE_HOME"]) / ".history/rx-v1.sqlite") as db:
        now = time.time_ns() // 1000
        db.execute(
            "INSERT INTO sessions(id,probe,uart,transport,started)"
            " VALUES ('example','fixture',0,'usb',?)",
            (now,),
        )
        for chunk in [b"boot OK\nPASS", b"WORD=fake-secret\nready"]:
            db.execute(
                "INSERT INTO chunks(session,received,lost,payload,generation)"
                " VALUES ('example',?,0,?,0)",
                (now, chunk),
            )


def check(server, live=False):
    def send(method, params, index=None):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if index is not None:
            msg["id"] = index
        server.stdin.write(json.dumps(msg) + "\n")
        server.stdin.flush()

    def read(index):
        assert select.select([server.stdout], [], [], 6)[0], "MCP timeout"
        reply = json.loads(server.stdout.readline())
        assert reply["id"] == index, reply
        return reply["result"]

    send(
        "initialize",
        {
            "protocolVersion": "2025-06-18",
            "clientInfo": {"name": "fixture", "version": "1"},
            "capabilities": {},
        },
        1,
    )
    assert "tools" in read(1)["capabilities"]
    send("notifications/initialized", {})
    send("tools/list", {}, 2)
    tools = {t["name"] for t in read(2)["tools"]}
    assert {"read_recording", "list_recordings", "uart_exchange"} <= tools
    assert not {"decide", "revoke"} & tools
    send("tools/call", {"name": "list_recordings", "arguments": {}}, 3)
    assert "example" in str(read(3))
    call = {"name": "read_recording", "arguments": {"id": "example"}}
    for i, choice in enumerate(["deny", "once", "allow", None, "deny"], 4):
        send("tools/call", call, i)
        if choice:
            for _ in range(40):
                pending = invoke("agent", "permissions")["requests"]
                if pending:
                    break
                time.sleep(0.05)
            assert len(pending) == 1
            item = pending[0]
            invoke("agent", "decide", item["id"], choice)
        result = read(i)
        assert "fake-secret" not in str(result)
        if choice == "deny":
            assert result["isError"]
        else:
            assert "boot OK" in str(result) and "[redacted]" in str(result)
        if choice is None:
            invoke("agent", "revoke", item["client"])
    print("MCP tools, deny, once, scoped allow, revoke and split-secret filtering passed")

    if live:

        def session(action):
            invoke("--probe", "fixture", "--via", "wifi", "session", action)

        exchange = {
            "name": "uart_exchange",
            "arguments": {
                "probe": "fixture",
                "uart": 0,
                "send": "hello",
                "expect": "hello",
                "timeout": 2,
            },
        }
        session("start")
        try:
            for i in range(9, 16):
                exchange["arguments"]["expect"] = "no-such-reply" if i == 13 else "hello"
                if i == 15:
                    exchange["arguments"]["send"] = "different hello"
                send("tools/call", exchange, i)
                if i not in (11, 13):
                    for _ in range(40):
                        pending = invoke("agent", "permissions")["requests"]
                        if pending:
                            break
                        time.sleep(0.05)
                    assert len(pending) == 1
                    if i == 9:
                        session("stop")
                        session("start")
                    invoke(
                        "agent",
                        "decide",
                        pending[0]["id"],
                        "allow" if i in (10, 12, 14) else "once",
                    )
                result = read(i)
                if i == 9:
                    assert result["isError"] and "session changed" in str(result)
                elif i == 13:
                    assert result["isError"] and "timed out" in str(result)
                else:
                    assert "hello" in str(result) and not result.get("isError")
                if i == 11:
                    session("stop")
                    session("start")
        finally:
            session("stop")
        print("MCP live exchange, stale consent rejection and replacement scope passed")


def exercise(live=False):
    fixture()
    with subprocess.Popen(["tznprobe", "agent", "mcp"], stdin=-1, stdout=-1, text=True) as server:
        try:
            check(server, live)
        finally:
            server.stdin.close()
            try:
                server.wait(timeout=4)
            except subprocess.TimeoutExpired:
                server.kill()
                raise


def main():
    with tempfile.TemporaryDirectory() as home:
        os.environ["TZNPROBE_HOME"] = home
        exercise()


if __name__ == "__main__":
    main()
