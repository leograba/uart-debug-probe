import asyncio
import os
import ssl
import struct
import zlib
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
import wireless as radio

import terminal


def test_profile_exact_layout_and_seed_rotation():
    keys = [os.urandom(32) for _ in range(4)]
    first, second = (radio.payload(b"ssid", b"passphrase", keys) for _ in range(2))
    assert first != second and len(first) == 557
    raw = bytes.fromhex(first.decode())
    assert raw[:7] == b"\x01\x04\x0assid"
    assert raw[35:45] == b"passphrase"
    assert raw[98:226] == b"".join(keys)
    assert zlib.crc32(raw[:-4]) == struct.unpack("<I", raw[-4:])[0]


@pytest.mark.parametrize(
    "ssid,key",
    [(b"", b"long enough"), (b"a" * 33, b"long enough"), (b"ssid", b""), (b"ssid", b"x" * 64)],
)
def test_reject_unsupported_profile(ssid, key):
    with pytest.raises(RuntimeError):
        radio.payload(ssid, key, [])


def test_private_keys_cannot_overwrite(tmp_path):
    folder = tmp_path / "private"
    keys = [os.urandom(32) for _ in range(4)]
    radio.activate_keys(radio.stage_keys(folder, keys))
    for n, k in enumerate(keys):
        p = radio.key_path(folder, n % 2, n >= 2)
        assert p.read_bytes() == k
        assert p.stat().st_mode & 0o077 == 0
    with pytest.raises(FileExistsError):
        radio.activate_keys(radio.stage_keys(folder, keys))
    folder.chmod(0o755)
    with pytest.raises(RuntimeError):
        radio.activate_keys(radio.stage_keys(folder, keys))


def test_tls_records_and_key_separation():
    async def run():
        key = os.urandom(32)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.maximum_version = ssl.TLSVersion.TLSv1_2
        ctx.set_ciphers(radio.CIPHER)
        ctx.set_psk_server_callback(lambda identity: key if identity == "probe" else b"")

        async def echo(reader, writer):
            await radio.copy(reader, writer)
            writer.close()

        async with await asyncio.start_server(echo, "127.0.0.1", 0, ssl=ctx) as remote:
            port = remote.sockets[0].getsockname()[1]
            with pytest.raises(OSError):
                await asyncio.wait_for(
                    asyncio.open_connection("127.0.0.1", port, ssl=radio.context(os.urandom(32))), 3
                )
            async with await asyncio.start_server(
                lambda r, w: radio.relay(r, w, "127.0.0.1", port, radio.context(key)),
                "127.0.0.1",
                0,
            ) as local:
                client, writer = await asyncio.open_connection(
                    "127.0.0.1", local.sockets[0].getsockname()[1]
                )
                data = b"\xff" + bytes(range(256)) * 128
                writer.write(data)
                assert await asyncio.wait_for(client.readexactly(len(data)), 4) == data
                writer.close()
                await writer.wait_closed()

    asyncio.run(asyncio.wait_for(run(), 10))


def test_browser_rejects_foreign_host_and_origin():
    from websockets.datastructures import Headers

    conn = Mock(local_address=("127.0.0.1", 4242))
    for host, origin in [
        ("example.com", "http://127.0.0.1:4242"),
        ("127.0.0.1:4242", "https://example.com"),
    ]:
        request = SimpleNamespace(path="/stream", headers=Headers({"Host": host, "Origin": origin}))
        terminal.http(conn, request)
        assert conn.respond.call_args.args[0] == 403


def test_browser_never_opens_uart_without_session(monkeypatch):
    from unittest.mock import AsyncMock

    connect = Mock()
    monkeypatch.setattr(terminal.serial, "serial_for_url", connect)
    socket = AsyncMock()
    socket.recv.return_value = "unexpected"
    asyncio.run(terminal.stream(socket, None, "expected"))
    socket.close.assert_awaited_once()
    connect.assert_not_called()


@pytest.mark.parametrize("ready", [False, True])
def test_failed_provisioning_never_activates_keys(tmp_path, ready, monkeypatch):
    responses = ([None] if ready else []) + [RuntimeError("secret frame")]
    monkeypatch.setattr(radio.hw, "receive", Mock(side_effect=responses))
    console = Mock()
    console.write.return_value = 3
    with pytest.raises(RuntimeError) as error:
        radio.provision(console, tmp_path, [os.urandom(32) for _ in range(4)], b"abc")
    assert not list(tmp_path.glob("*.key"))
    assert len(list(tmp_path.glob("*.key.new"))) == (4 if ready else 0)
    if ready:
        assert "secret frame" not in str(error.value)


def test_plain_request_never_dials_device(monkeypatch):
    from unittest.mock import AsyncMock

    connect = AsyncMock()
    monkeypatch.setattr(asyncio, "open_connection", connect)
    reader = AsyncMock()
    reader.read.return_value = b"G"
    writer = Mock()
    asyncio.run(radio.relay(reader, writer, "unused", 0, None))
    connect.assert_not_called()
    writer.close.assert_called_once()


def test_control_key_extension(tmp_path):
    keys = [os.urandom(32) for _ in range(5)]
    raw = bytes.fromhex(radio.payload(b"ssid", b"passphrase", keys).decode())
    assert len(raw) == 310 and raw[98:226] == b"".join(keys[:4])
    assert raw[274:306] == keys[-1]
    assert zlib.crc32(raw[:-4]) == struct.unpack("<I", raw[-4:])[0]
    folder = tmp_path / "private"
    radio.activate_keys(radio.stage_keys(folder, keys))
    assert (folder / "control.key").read_bytes() == keys[4]
