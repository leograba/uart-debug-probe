"""Pair by USB and adapt the Pico's TLS-PSK endpoints to local RFC 2217 clients."""

import asyncio
import contextlib
import getpass
import os
import re
import secrets
import ssl
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path

import hardware as hw

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_KEYS = ROOT / ".probe/private"
CIPHER = "PSK-AES128-GCM-SHA256"


def arguments(commands):
    test = commands.add_parser("test-wireless", help="Exercise paired UARTs via Wi-Fi and USB")
    test.add_argument("--port", required=True)
    test.add_argument("--keys", type=Path, default=DEFAULT_KEYS)
    pair = commands.add_parser("pair", help="Pair this computer and configure Wi-Fi over USB")
    pair.add_argument("--port", required=True, help="Verified physical USB path")
    pair.add_argument(
        "--current", metavar="INTERFACE", help="Use the active NetworkManager profile"
    )
    pair.add_argument("--keys", type=Path, default=DEFAULT_KEYS)
    for name, help_text in [
        ("tunnel", "Expose one paired UART on localhost for an RFC 2217 client"),
        ("terminal", "Open the local browser terminal for a paired probe"),
    ]:
        remote = commands.add_parser(name, help=help_text)
        remote.add_argument("--host", required=True, help="Probe IP or mDNS name")
        remote.add_argument("--keys", type=Path, default=DEFAULT_KEYS)
        remote.add_argument("--uart", type=int, choices=[0, 1], default=0)
        remote.add_argument("--monitor", action="store_true", help="Read-only observer")
        remote.add_argument("--local", type=int, default=0, help="Loopback port (0 = assign)")
        if name == "terminal":
            remote.add_argument("--baud", type=int, default=115200)
            remote.add_argument("--no-open", action="store_true")


def network(interface):
    def query(field, *args):
        result = subprocess.run(
            ["nmcli", "--terse", "--escape", "no", "--show-secrets", "-g", field, *args],
            capture_output=True,
            timeout=10,
        )
        hw.require(not result.returncode, "Cannot read the selected Wi-Fi profile")
        return result.stdout.removesuffix(b"\n")

    uuid = query("GENERAL.CON-UUID", "device", "show", interface)
    hw.require(re.fullmatch(rb"[a-fA-F0-9-]{36}", uuid), "No active connection")
    profile = ("connection", "show", "uuid", uuid.decode())
    hw.require(
        query("802-11-wireless-security.key-mgmt", *profile) == b"wpa-psk",
        "Select a WPA2 personal wireless network",
    )
    return query("802-11-wireless.ssid", *profile), query("802-11-wireless-security.psk", *profile)


def payload(ssid, password, keys):
    hw.require(1 <= len(ssid) <= 32, "SSID must be 1 to 32 bytes")
    hw.require(8 <= len(password) <= 63 and b"\0" not in password, "Expected WPA2 passphrase")
    raw = struct.pack(
        "<BBB32s63s128s48s",
        1,
        len(ssid),
        len(password),
        ssid,
        password,
        b"".join(keys),
        secrets.token_bytes(48),
    )
    return (raw + struct.pack("<I", zlib.crc32(raw))).hex().encode() + b"\r"


def key_path(folder, uart, monitor):
    return folder / f"{'monitor' if monitor else 'uart'}{uart}.key"


def save_keys(folder, keys):
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    hw.require(
        not folder.is_symlink() and folder.stat().st_mode & 0o077 == 0,
        "Key directory must be private (chmod 700)",
    )
    for i, key in enumerate(keys):
        path = key_path(folder, i % 2, i >= 2)
        with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as f:
            f.write(key)


def pair(args):
    paths = hw.ports(args.port)
    if args.current:
        ssid, password = network(args.current)
    else:
        hw.require(sys.stdin.isatty(), "Use a terminal for private passphrase entry")
        ssid = input("Network name: ").encode()
        password = getpass.getpass("WPA2 passphrase: ").encode()
    keys = [secrets.token_bytes(32) for _ in range(4)]
    message = payload(ssid, password, keys)
    with hw.connect(paths[0]) as console:
        status = hw.identify(console)
        hw.require(
            "mode=live" in status and status.count("dtr=0 active=0") == 2,
            "Close USB data sessions and stop diagnostics before pairing",
        )
        sessions = hw.command(console, "sessions", "UART1 owner=")
        hw.require(
            sessions.count("owner=none monitor=0") == 2,
            "Stop remote sessions and monitors before pairing",
        )
        hw.require(
            not any(key_path(args.keys, i % 2, i >= 2).exists() for i in range(4)),
            "Keys already exist. Use --keys with a new private directory for re-pairing",
        )
        save_keys(args.keys, keys)
        console.write(b"pair\r")
        hw.receive(console, ["pair ready v1"])
        # Never echo the secret frame into an exception, even on a truncated response.
        try:
            hw.require(console.write(message) == len(message), "Short USB write")
            hw.receive(console, ["pair result=0"], timeout=5)
        except (OSError, RuntimeError):
            raise RuntimeError(
                "Pairing was not confirmed. Check console and retry with new keys"
            ) from None
        print("Pairing saved. Rebooting the probe.", flush=True)
        console.write(b"reboot\r")
        start = time.monotonic()
        while time.monotonic() - start < 6:
            try:
                hw.ports(args.port)
            except (FileNotFoundError, RuntimeError):
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("Reboot not observed")
    path = hw.wait_for(hw.ports, args.port)[0]
    time.sleep(0.5)
    with hw.connect(path) as console:
        hw.identify(console)
        deadline = time.monotonic() + 32
        last = None
        while time.monotonic() < deadline:
            status = hw.command(console, "wifi status", "wifi=")
            if status != last:
                print(status.strip(), flush=True)
                last = status
            if "wifi=online" in status:
                print(f"Keep the four private endpoint keys in {args.keys}")
                return
            time.sleep(0.5)
        raise RuntimeError("Pairing saved, Wi-Fi not online. Check 'wifi status' over USB")


def context(key):
    hw.require(len(key) == 32 and ssl.HAS_PSK, "Requires a 32-byte key and OpenSSL PSK support")
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    # TLS 1.2 PSK authenticates both parties with the port-specific secret.
    # No X.509 credentials or certificate-based suites are accepted.
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    ctx.minimum_version = ctx.maximum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_ciphers(CIPHER)
    ctx.set_psk_client_callback(lambda hint: ("probe", key))
    return ctx


async def copy(reader, writer):
    # Stay below the Pico's 2048-byte TLS receive limit.
    while data := await reader.read(1024):
        writer.write(data)
        await asyncio.wait_for(writer.drain(), 15)


async def relay(reader, writer, host, port, tls):
    remote = None
    tasks = []
    try:
        peer, remote = await asyncio.wait_for(
            asyncio.open_connection(host, port, ssl=tls, ssl_handshake_timeout=6), 10
        )
        tasks = [asyncio.create_task(copy(reader, remote)), asyncio.create_task(copy(peer, writer))]
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in done:
            task.result()
    except (OSError, TimeoutError) as exc:
        print(f"Remote connection closed: {exc}", file=sys.stderr)
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        writer.close()
        if remote:
            remote.close()
            with contextlib.suppress(OSError, TimeoutError):
                await asyncio.wait_for(remote.wait_closed(), 2)


async def tunnel(args, local):
    path = key_path(args.keys, args.uart, args.monitor)
    hw.require(
        path.is_file() and not path.is_symlink() and path.stat().st_mode & 0o077 == 0,
        f"Missing or accessible to others: {path}. Pair first and use chmod 600",
    )
    tls = context(path.read_bytes())
    port = (4100 if args.monitor else 4000) + args.uart
    return await asyncio.start_server(
        lambda r, w: relay(r, w, args.host, port, tls), "127.0.0.1", local
    )


async def run(args):
    browser = args.cmd == "terminal"
    async with await tunnel(args, 0 if browser else args.local) as server:
        url = f"rfc2217://127.0.0.1:{server.sockets[0].getsockname()[1]}"
        if browser:
            import terminal

            await terminal.run(args, url)
        else:
            print(f"Connect your RFC 2217 client to {url}", flush=True)
            await server.serve_forever()


def dispatch(args):
    if args.cmd == "test-wireless":
        import wireless_test

        asyncio.run(wireless_test.run(args))
    elif args.cmd == "pair":
        pair(args)
    else:
        with contextlib.suppress(KeyboardInterrupt):
            asyncio.run(run(args))
