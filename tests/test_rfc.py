import socket
import subprocess
from concurrent.futures import ThreadPoolExecutor

import pytest
import serial


@pytest.fixture(scope="module")
def codec(tmp_path_factory):
    exe = tmp_path_factory.mktemp("rfc") / "echo"
    subprocess.run(
        [
            "gcc",
            "-Wall",
            "-Werror",
            "-Iapp/src",
            "app/src/rfc2217.c",
            "tests/rfc_echo.c",
            "-o",
            exe,
        ],
        check=True,
    )
    return exe


def serve(listener, codec):
    listener.settimeout(5)
    conn, _ = listener.accept()
    with conn:
        subprocess.run([codec], stdin=conn, stdout=conn, timeout=12, check=True)


def test_pyserial_negotiates_binary_and_changes_line(codec):
    with socket.create_server(("127.0.0.1", 0)) as listener, ThreadPoolExecutor(1) as pool:
        task = pool.submit(serve, listener, codec)
        url = f"rfc2217://127.0.0.1:{listener.getsockname()[1]}"
        with serial.serial_for_url(url, timeout=3) as uart:
            uart.baudrate = 115200
            uart.bytesize = 7
            uart.parity = "E"
            uart.stopbits = 2
            uart.dtr = False
            uart.dtr = True
            message = bytes(range(256)) * 4 + b"\xff\xff\x00"
            uart.write(message)
            assert uart.read(len(message)) == message
        task.result()


NEGOTIATE = bytes.fromhex("fffb2c fffd2c fffb00 fffd00")


@pytest.mark.parametrize(
    "bad",
    [
        b"data",
        b"\xff\xff",
        b"\xff\xfa,\x01\xff\xf0",
        NEGOTIATE + b"\xff\xfa,\x01abcd\xff\xff",
        NEGOTIATE + b"\xff\xfa,\x01abcdef",
    ],
)
def test_reject_plain_data_or_malformed_commands(codec, bad):
    assert subprocess.run([codec], input=bad, capture_output=True, timeout=2).returncode == 1


def test_escaped_baud_and_unknown_suboption(codec):
    query = bytes.fromhex("fffa 2c01 0001ffff00 fff0")
    result = subprocess.run(
        [codec],
        input=NEGOTIATE + b"\xff\xfa!junk\xff\xf0" + query,
        capture_output=True,
        check=True,
        timeout=2,
    )
    assert result.stdout.endswith(bytes.fromhex("fffa 2c65 0001ffff00 fff0"))


def test_browser_reconnects_through_single_use_tls_relay(codec, tmp_path, monkeypatch):
    """Local end-to-end check using the firmware parser and disposable keys."""
    import asyncio
    import json
    import os
    import ssl
    from types import SimpleNamespace

    import wireless
    from websockets.asyncio.client import connect

    import terminal

    key = os.urandom(32)
    keys = tmp_path / "keys"
    wireless.activate_keys(wireless.stage_keys(keys, [key] + [os.urandom(32) for _ in range(3)]))
    args = SimpleNamespace(keys=keys, host="127.0.0.1", uart=0, monitor=False, baud=115200)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.maximum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_ciphers(wireless.CIPHER)
    ctx.set_psk_server_callback(lambda identity: key if identity == "probe" else b"")

    async def board(reader, writer):
        process = await asyncio.create_subprocess_exec(
            codec, stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE
        )
        send = asyncio.create_task(wireless.copy(process.stdout, writer))
        try:
            await wireless.copy(reader, process.stdin)
        finally:
            process.stdin.close()
            await process.wait()
            await send
            writer.close()

    async def exercise():
        async with await asyncio.start_server(board, "127.0.0.1", 0, ssl=ctx) as device:
            relay = wireless.relay

            async def route(reader, writer, host, port, tls):
                assert port == 4000
                await relay(reader, writer, host, device.sockets[0].getsockname()[1], tls)

            monkeypatch.setattr(wireless, "relay", route)
            async with terminal.serve(
                lambda ws: terminal.stream(ws, args, "proof"),
                "127.0.0.1",
                0,
                process_request=terminal.http,
            ) as server:
                host = f"127.0.0.1:{server.sockets[0].getsockname()[1]}"
                for data in [b"hello", b"\x00\xff\xff\x7f"]:
                    async with connect(
                        f"ws://{host}/stream", origin=f"http://{host}", proxy=None
                    ) as ws:
                        await ws.send("proof")
                        assert json.loads(await ws.recv()) == {
                            "uart": 0,
                            "baud": 115200,
                            "monitor": False,
                        }
                        await ws.send(data)
                        result = b""
                        while len(result) < len(data):
                            result += await ws.recv()
                        assert result == data

    async def run():
        await asyncio.wait_for(exercise(), 12)

    asyncio.run(run())
