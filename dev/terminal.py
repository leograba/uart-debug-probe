"""Serve the bundled terminal only on loopback. The browser never gets a PSK."""

import asyncio
import json
import secrets
import webbrowser
from http import HTTPStatus
from pathlib import Path

import serial
import wireless
from websockets.asyncio.server import serve
from websockets.exceptions import ConnectionClosed

ROOT = Path(__file__).resolve().parents[1]
VENDOR = ROOT / ".probe/terminal"
SITE = ROOT / "terminal"
FILES = {
    "/": (SITE / "index.html", "text/html"),
    "/terminal.css": (SITE / "terminal.css", "text/css"),
    "/terminal.js": (SITE / "terminal.js", "text/javascript"),
    "/xterm.js": (VENDOR / "xterm.js", "text/javascript"),
    "/addon-fit.js": (VENDOR / "addon-fit.js", "text/javascript"),
    "/xterm.css": (VENDOR / "xterm.css", "text/css"),
}


def http(connection, request):
    host = f"127.0.0.1:{connection.local_address[1]}"
    if request.headers.get_all("Host") != [host]:
        return connection.respond(HTTPStatus.FORBIDDEN, "Invalid host")
    if request.path == "/stream":
        if request.headers.get_all("Origin") != ["http://" + host]:
            return connection.respond(HTTPStatus.FORBIDDEN, "Invalid origin")
        return None
    if request.path not in FILES:
        return connection.respond(HTTPStatus.NOT_FOUND, "Unknown resource")
    path, content_type = FILES[request.path]
    response = connection.respond(HTTPStatus.OK, path.read_text())
    del response.headers["Content-Type"]
    response.headers["Content-Type"] = content_type + "; charset=utf-8"
    response.headers["Cache-Control"] = "no-store"
    response.headers["Referrer-Policy"] = "no-referrer"
    response.headers["Content-Security-Policy"] = (
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
        f"connect-src ws://{host}; frame-ancestors 'none'; base-uri 'none'"
    )
    return response


async def display(ws, uart):
    while True:
        if uart.in_waiting > 65536:
            raise RuntimeError("Terminal fell behind")
        data = await asyncio.to_thread(uart.read, min(4096, uart.in_waiting or 1))
        if data:
            await asyncio.wait_for(ws.send(data), 5)


async def keyboard(ws, uart, monitor):
    async for data in ws:
        if monitor or not isinstance(data, bytes):
            await ws.close(1008, "Unexpected input")
            return
        await asyncio.wait_for(asyncio.to_thread(uart.write, data), 5)


async def stream(ws, args, token):
    uart = None
    tasks = []
    try:
        proof = await asyncio.wait_for(ws.recv(), 5)
        if not isinstance(proof, str) or not secrets.compare_digest(proof.encode(), token.encode()):
            await ws.close(1008, "Invalid session")
            return
        # Open a single-use loopback endpoint only after browser authentication.
        server = await wireless.tunnel(args, 0, once=True)
        try:
            url = f"rfc2217://127.0.0.1:{server.sockets[0].getsockname()[1]}"
            uart = await asyncio.to_thread(
                serial.serial_for_url, url, baudrate=args.baud, timeout=0.1
            )
        finally:
            server.close()
        await ws.send(json.dumps({"uart": args.uart, "baud": args.baud, "monitor": args.monitor}))
        tasks = [
            asyncio.create_task(display(ws, uart)),
            asyncio.create_task(keyboard(ws, uart, args.monitor)),
        ]
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in done:
            task.result()
    except ConnectionClosed:
        pass
    except (OSError, ValueError, RuntimeError):
        await ws.close(1011, "Probe unavailable, busy or incompatible settings")
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)
        if uart:
            await asyncio.to_thread(uart.close)


async def run(args):
    token = secrets.token_urlsafe(32)
    async with serve(
        lambda ws: stream(ws, args, token),
        "127.0.0.1",
        args.local,
        process_request=http,
        compression=None,
        max_size=16384,
    ) as site:
        page = f"http://127.0.0.1:{site.sockets[0].getsockname()[1]}/#{token}"
        print(f"Private terminal link (Ctrl+C to stop): {page}", flush=True)
        if not args.no_open:
            await asyncio.to_thread(webbrowser.open, page)
        await site.serve_forever()
