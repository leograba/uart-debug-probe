"""Opt-in interoperability checks. Disconnect all target hardware before physical tests."""

import argparse
import asyncio
import contextlib
import json
import os
import pty
import select
import ssl
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import agent_check
import hardware
import pexpect
import serial
import wireless
import workflow_check
from labgrid import Target
from labgrid.driver import SerialDriver
from labgrid.resource import NetworkSerialPort


@contextlib.contextmanager
def process(*args, stdin=subprocess.PIPE):
    with subprocess.Popen(args, stdin=stdin, stdout=subprocess.PIPE, bufsize=0) as child:
        try:
            yield child
        finally:
            child.terminate()
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                child.kill()


def echo(child, message, input_stream=None, passive=False):
    if not passive:
        (input_stream or child.stdin).write(message)
    received = b""
    deadline = time.monotonic() + 6
    while message not in received and time.monotonic() < deadline:
        if select.select([child.stdout], [], [], 0.5)[0]:
            chunk = child.stdout.read(1024)
            if not chunk:
                break
            received = (received + chunk)[-8192:]
    assert message in received, f"echo missing ({len(received)} bytes received)"


def legacy_clients(path):
    # Keep these programs away from a developer's personal terminal settings.
    with tempfile.TemporaryDirectory() as home:
        for app, flags in (
            ("picocom", ["--noinit", "--noreset"]),
            ("tio", ["-n"]),
            ("minicom", ["-o", "-D"]),
        ):
            child = pexpect.spawn(
                app,
                [*flags, path],
                timeout=5,
                echo=False,
                env=dict(os.environ, TERM="xterm", HOME=home, XDG_CONFIG_HOME=home),
            )
            try:
                time.sleep(0.6)
                message = b"legacyEchoTzn"
                child.send(message)
                child.expect_exact(message)
                print(f"{app} passed", flush=True)
            finally:
                child.close(force=True)


def clients(args, *, physical=False):
    with process(*args, "tunnel") as server:
        assert select.select([server.stdout], [], [], 10)[0]
        url = server.stdout.readline().decode().strip()
        assert url.startswith("rfc2217://127.0.0.1:")
        port = int(url.rsplit(":", 1)[1])
        with serial.serial_for_url(url, timeout=5) as uart:
            uart.baudrate = 57600
            data = bytes(range(256)) * 8
            uart.write(data)
            assert uart.read(len(data)) == data
            uart.baudrate = 115200
        print("pySerial binary loopback passed", flush=True)
        target = Target("local")
        NetworkSerialPort(target, None, host="127.0.0.1", port=port, speed=115200)
        driver = SerialDriver(target, None)
        target.activate(driver)
        try:
            driver.write(data)
            assert driver.read(size=len(data), timeout=6) == data
        finally:
            target.deactivate(driver)
        print("labgrid NetworkSerialPort and SerialDriver passed", flush=True)
        master, slave = pty.openpty()
        with (
            os.fdopen(master, "wb", buffering=0) as keyboard,
            os.fdopen(slave, "rb") as tty,
            process(
                sys.executable, "-m", "serial.tools.miniterm", "--raw", url, "115200", stdin=tty
            ) as term,
        ):
            time.sleep(1)
            echo(term, b"miniterm-test", keyboard)
            keyboard.write(b"\x1d")
            term.wait(timeout=4)
        print("Miniterm passed", flush=True)
        with process("gensiot", f"telnet(rfc2217=true),tcp,127.0.0.1,{port}") as gen:
            time.sleep(1)
            echo(gen, b"gensio-test")
        print("gensio passed", flush=True)
    time.sleep(0.3)
    with process(*args, "terminal") as term:
        time.sleep(0.5)
        echo(term, data)
        if physical:
            with process(*args, "--monitor", "terminal") as monitor:
                time.sleep(1)
                # The writer and observer must receive exactly the same new UART bytes.
                packet = b"observer-echo" + bytes(range(256))
                echo(term, packet)
                echo(monitor, packet, passive=True)
                denied = subprocess.run([*args, "terminal"], stdin=subprocess.DEVNULL, timeout=3)
                assert denied.returncode != 0
            print("monitor and writer exclusion passed", flush=True)
    piped = subprocess.run(
        [*args, "terminal"], input=b"piped input", capture_output=True, check=True, timeout=10
    )
    assert piped.stdout == b"piped input"
    print("CLI terminal passed", flush=True)
    time.sleep(0.3)
    path = subprocess.check_output([*args, "attach"], timeout=40, text=True).strip()
    try:
        for _ in range(2):
            with serial.Serial(path, 115200, timeout=5) as uart:
                uart.write(data)
                assert uart.read(len(data)) == data
        legacy_clients(path)
    finally:
        subprocess.run([*args, "detach"], timeout=6, check=True)
    assert not Path(path).is_symlink()
    print("virtual port open, reopen and detach passed", flush=True)


def programmable(args):
    def run(*cmd, data=b"", check=True):
        return subprocess.run(
            [*args, *cmd, "--json"], input=data, capture_output=True, timeout=12, check=check
        )

    for private in (False, True):
        before = json.loads(run("history", "list").stdout)["sessions"]
        run("session", "start", *(["--private"] if private else []))
        try:
            assert run("session", "start", check=False).returncode
            assert run("session", "send", data=bytes(4097), check=False).returncode
            with subprocess.Popen(
                [*args, "session", "expect", "ready", "--json"], stdout=subprocess.PIPE
            ) as watch:
                time.sleep(0.3)
                packet = b"\x00\xffready"
                result = run("session", "send", data=packet)
                assert json.loads(result.stdout)["sent"] == len(packet)
                assert bytes(json.loads(watch.communicate(timeout=12)[0])["data"]) == packet
            if not private:
                for _ in range(5):
                    failure = run("session", "expect", "idle", "--timeout", "1", check=False)
                    assert b"expect timed out" in failure.stderr
            for _ in range(6):
                result = run("session", "expect", "ready", "--send", data=packet)
                assert bytes(json.loads(result.stdout)["data"]) == packet
        finally:
            run("session", "stop")
        after = json.loads(run("history", "list").stdout)["sessions"]
        assert len(after) == len(before) + int(not private)
        if not private:
            logs = json.loads(run("history", "logs", after[0]["id"]).stdout)
            assert b"".join(bytes(b["data"]) for b in logs["blocks"]) == packet * 7
    print("programmable session send, expect, exclusion and private history passed", flush=True)


async def synthetic(folder):
    key = os.urandom(32)
    control = os.urandom(32)
    wireless.activate_keys(
        wireless.stage_keys(folder / "keys", [key, *[os.urandom(32) for _ in range(3)], control])
    )
    (folder / "keys/profile.toml").write_text('version=1\nalias="fixture"\nserial="fixture"\n')
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.maximum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_ciphers(wireless.CIPHER)
    ctx.set_psk_server_callback(lambda name: key if name == "probe" else b"")
    codec = folder / "echo"
    subprocess.run(
        ["cc", "-Iapp/src", "app/src/rfc2217.c", "tests/rfc_echo.c", "-o", codec], check=True
    )

    async def board(reader, writer):
        child = await asyncio.create_subprocess_exec(codec, stdin=-1, stdout=-1)
        send = asyncio.create_task(wireless.copy(child.stdout, writer))
        try:
            await wireless.copy(reader, child.stdin)
        except OSError:
            pass
        finally:
            child.stdin.close()
            await child.wait()
            await asyncio.gather(send, return_exceptions=True)
            writer.close()

    os.environ["TZNPROBE_HOME"] = str(folder / "profiles")
    async with await asyncio.start_server(board, "127.0.0.1", 4000, ssl=ctx):
        agent_check.invoke(
            "--host", "127.0.0.1", "--keys", folder / "keys", "import", "--alias", "fixture"
        )
        await asyncio.to_thread(agent_check.exercise, True)
        await workflow_check.exercise(control)
        await asyncio.to_thread(
            programmable,
            ["tznprobe", "--via", "wifi", "--host", "127.0.0.1", "--keys", folder / "keys"],
        )
        await asyncio.to_thread(
            clients, ["tznprobe", "--via", "wifi", "--host", "127.0.0.1", "--keys", folder / "keys"]
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile")
    parser.add_argument("--port")
    parser.add_argument("--via", choices=["usb", "wifi"])
    args = parser.parse_args()
    if not any(vars(args).values()):
        with tempfile.TemporaryDirectory() as work:
            asyncio.run(synthetic(Path(work)))
        return
    if not __debug__:
        parser.error("hardware checks require assertions enabled")
    if not all(vars(args).values()):
        parser.error("hardware checks require --profile, --port and --via")
    paths = hardware.ports(args.port)
    devices = json.loads(subprocess.check_output(["tznprobe", "list", "--json"]))
    profile = next(d for d in devices if d["alias"] == args.profile)
    assert profile["usb"]["ports"] == list(paths)
    with hardware.connect(paths[0]) as console:
        status = hardware.identify(console)
        assert "mode=live" in status and status.count("dtr=0 active=0") == 2
        assert (
            hardware.command(console, "sessions", "UART1 owner=").count("owner=none monitor=0") == 2
        )
        if args.via == "wifi":
            assert "host=" + profile["host"] + " " in hardware.command(
                console, "wifi status", "wifi=online"
            )
        hardware.command(console, "selftest on", "selftest enabled")
        try:
            programmable(["tznprobe", "--via", args.via, "--probe", args.profile])
            time.sleep(0.4)
            clients(["tznprobe", "--via", args.via, "--probe", args.profile], physical=True)
        finally:
            hardware.command(console, "selftest off", "selftest disabled")


if __name__ == "__main__":
    main()
