"""Opt-in on-device tests. Only connect to the IP reported by the USB probe."""

import asyncio
import re
import time
from contextlib import AsyncExitStack
from types import SimpleNamespace

import hardware as hw
import serial
import wireless


def exchange(uart, index, size):
    data = bytes((i * 37 + index * 83) % 256 for i in range(size))
    start = time.monotonic()
    hw.require(uart.write(data) == size, "Short serial write")
    received = uart.read(size)
    hw.require(received == data, f"UART{index}: binary mismatch ({len(received)}/{size})")
    print(f"UART{index}: {size} bytes matched in {time.monotonic() - start:.2f}s", flush=True)


def open_uart(url, baud=115200):
    return serial.serial_for_url(url, baudrate=baud, timeout=20)


async def exercise(console, paths, urls):
    hw.command(console, "stats reset", "Counters reset")
    hw.command(console, "selftest on", "selftest enabled")
    try:
        async with AsyncExitStack() as stack:
            a = stack.enter_context(await asyncio.to_thread(open_uart, urls[0]))
            b = stack.enter_context(await asyncio.to_thread(open_uart, urls[1]))
            # An unavailable USB writer cannot reconfigure a wireless session.
            with hw.connect(paths[1], 9600) as busy:
                busy.write(b"denied")
                await asyncio.sleep(0.1)
                hw.command(console, "sessions", "UART0 owner=wifi", "UART1 owner=wifi")
                hw.command(console, "status", "UART0 dtr=1 active=1 baud=115200")
            await asyncio.gather(
                asyncio.to_thread(exchange, a, 0, 65536), asyncio.to_thread(exchange, b, 1, 65536)
            )
            stats = hw.command(console, "stats", "UART1 tx=")
            print(stats.strip())
            hw.require(
                stats.count("tx=65536 rx=65536 overflow=0 framing=0 errors=0") == 2,
                "Unexpected errors or extra data",
            )
            await asyncio.to_thread(setattr, a, "baudrate", 57600)
            hw.command(console, "status", "UART0 dtr=0 active=1 baud=57600")
            monitor = stack.enter_context(await asyncio.to_thread(open_uart, urls[2], 9600))
            second = stack.enter_context(await asyncio.to_thread(open_uart, urls[3], 9600))
            hw.command(
                console,
                "sessions",
                "UART0 owner=wifi monitor=1",
                "UART1 owner=wifi monitor=1",
                "baud=57600",
            )
            await asyncio.to_thread(exchange, b, 1, 256)
            observed = await asyncio.to_thread(second.read, 256)
            hw.require(
                observed == bytes((i * 37 + 83) % 256 for i in range(256)), "UART1 monitor mismatch"
            )
            await asyncio.to_thread(exchange, a, 0, 256)
            observed = await asyncio.to_thread(monitor.read, 256)
            hw.require(observed == bytes(i * 37 % 256 for i in range(256)), "Observer mismatch")
            print("Both monitors matched their writers at 57600 and 115200 baud")
            await asyncio.to_thread(monitor.write, b"denied")
            await asyncio.sleep(0.3)
            hw.command(console, "sessions", "UART0 owner=wifi monitor=0")
            await asyncio.to_thread(exchange, a, 0, 256)
            print("Monitor input closed only the monitor and injected no data")
            hw.command(console, "sessions close 0", "UART0 owner=none monitor=0")
            await asyncio.sleep(0.2)
            with hw.connect(paths[1]) as local:
                await asyncio.sleep(0.2)
                hw.command(console, "sessions", "UART0 owner=usb", "UART1 owner=wifi")
                await asyncio.gather(
                    asyncio.to_thread(exchange, local, 0, 512),
                    asyncio.to_thread(exchange, b, 1, 4096),
                )
            print("Independent USB and Wi-Fi writers passed")
    finally:
        hw.command(console, "selftest off", "selftest disabled")
        hw.command(console, "status", "mode=live")


async def run(args):
    paths = hw.ports(args.port)
    with hw.connect(paths[0]) as console:
        status = hw.identify(console)
        hw.require(
            "mode=live" in status and status.count("dtr=0 active=0") == 2,
            "Close all serial sessions first",
        )
        hw.require(
            hw.command(console, "sessions", "UART1 owner=").count("monitor=0") == 2,
            "Close monitors first",
        )
        state = hw.command(console, "wifi status", "wifi=")
        match = re.search(r"wifi=online ip=([0-9.]+)", state)
        hw.require(match, "Wait for wifi=online")
        async with AsyncExitStack() as stack:
            urls = []
            for n in range(4):
                endpoint = SimpleNamespace(
                    host=match[1], keys=args.keys, uart=n % 2, monitor=n >= 2
                )
                server = await stack.enter_async_context(await wireless.tunnel(endpoint, 0))
                urls.append(f"rfc2217://127.0.0.1:{server.sockets[0].getsockname()[1]}")
            await exercise(console, paths, urls)
