"""Linux-only discovery, checked UF2 installation and serial tests."""

import errno
import hashlib
import os
import re
import struct
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path

import serial

USB = Path("/sys/bus/usb/devices")
TTY = Path("/sys/class/tty")
BLOCK = Path("/sys/dev/block")
ROLES = ("Probe console", "Probe UART0", "Probe UART1")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def device(port, pid):
    require(re.fullmatch(r"[0-9]+-[0-9]+(?:\.[0-9]+)*", port), "Invalid USB path")
    root = (USB / port).resolve(strict=True)
    for key, expected in (("idVendor", "2e8a"), ("idProduct", pid)):
        require((root / key).read_text().strip() == expected, f"Unexpected {key} at {port}")
    return root


def ports(port):
    root = device(port, "0004")
    require(
        (root / "product").read_text().strip() in ("tznprobe", "UART Debug Probe"),
        "Not a tznprobe device",
    )
    require((root / "serial").read_text().strip(), "Missing probe serial")
    found = {}
    for tty in TTY.glob("ttyACM*"):
        interface = (tty / "device").resolve()
        if interface.parent != root:
            continue
        role = (interface / "interface").read_text().strip()
        require(role in ROLES and role not in found, "Unexpected or duplicate CDC interface")
        found[role] = "/dev/" + tty.name
    require(len(found) == 3, f"Expected three probe interfaces, found {list(found)}")
    return tuple(found[r] for r in ROLES)


def devices():
    """List only candidate bootloaders or fully matched runtime interfaces."""
    for root in sorted(USB.iterdir()):
        try:
            if (
                not (root / "idVendor").exists()
                or (root / "idVendor").read_text().strip() != "2e8a"
            ):
                continue
            pid = (root / "idProduct").read_text().strip()
            if pid == "0003":
                print(root.name, "RP2040 BOOTSEL")
            if pid == "0004":
                print(root.name, "Probe (console, UART0, UART1):", *ports(root.name))
        except (FileNotFoundError, RuntimeError):
            continue


def mountpoint(port):
    root = device(port, "0003")
    matches = []
    for entry in Path("/proc/self/mountinfo").read_text().splitlines():
        fields = entry.split()
        if (
            fields[fields.index("-") + 1] != "vfat"
            or fields[3] != "/"
            or "rw" not in fields[5].split(",")
        ):
            continue
        if root not in (BLOCK / fields[2]).resolve().parents:
            continue
        path = Path(fields[4].replace(r"\040", " "))
        if "Board-ID: RPI-RP2" in (path / "INFO_UF2.TXT").read_text().splitlines():
            matches.append(path)
    require(len(matches) == 1, f"Expected one writable RP2040 BOOTSEL mount at {port}")
    return matches[0]


def wait_for(check, port, timeout=15):
    deadline = time.monotonic() + timeout
    while True:
        try:
            return check(port)
        except (FileNotFoundError, RuntimeError) as exc:
            if time.monotonic() >= deadline:
                raise RuntimeError(f"Timeout waiting for {port}: {exc}") from exc
            time.sleep(0.1)


def validate_uf2(data):
    require(0 < len(data) <= 4 * 1024 * 1024 and len(data) % 512 == 0, "Bad UF2 size")
    for n in range(len(data) // 512):
        block = struct.unpack_from("<8I", data, n * 512)
        expected = (
            0x0A324655,
            0x9E5D5157,
            0x2000,
            0x10000000 + 256 * n,
            256,
            n,
            len(data) // 512,
            0xE48BFF56,
        )
        require(
            block == expected and struct.unpack_from("<I", data, n * 512 + 508)[0] == 0x0AB16F30,
            f"Not a contiguous RP2040 UF2 at block {n}",
        )


def image(out, guarded):
    variant = "guarded" if guarded else "normal"
    folder = out / variant / "zephyr"
    cfg = (folder / ".config").read_text().splitlines()
    require('CONFIG_BOARD_TARGET="rpi_pico/rp2040/w"' in cfg, "Incorrect board")
    require(
        ("CONFIG_PROBE_GUARDED=y" if guarded else "# CONFIG_PROBE_GUARDED is not set") in cfg,
        "Wrong image variant",
    )
    data = (folder / "zephyr.uf2").read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    require(
        (folder / "zephyr.uf2.sha256").read_text().strip() == f"{digest}  zephyr.uf2",
        "UF2 checksum mismatch",
    )
    validate_uf2(data)
    return data


def flash(out, port, guarded):
    data = image(out, guarded)
    variant = "guarded" if guarded else "normal"
    metadata = out / variant / "revision"
    require(metadata.is_file(), "Missing revision. Rebuild with ./probe check")
    revision = metadata.read_text().strip()
    require(revision, "Missing build revision")
    mount = mountpoint(port)
    print(f"Flashing {len(data)} bytes on {port} at {mount}", flush=True)
    # Keep the directory open across the final mount check. Never write via
    # a stale directory after the bootloader disappears.
    directory = os.open(mount, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        require(
            mountpoint(port) == mount and os.path.samestat(os.fstat(directory), mount.stat()),
            "BOOTSEL mount changed",
        )
        fd = os.open("probe.uf2", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=directory)
        written = False
        try:
            with os.fdopen(fd, "wb", buffering=0) as stream:
                require(stream.write(data) == len(data), "Incomplete UF2 write")
                written = True
                os.fsync(stream.fileno())
        except OSError as exc:
            if not written or exc.errno not in (errno.EIO, errno.ENODEV, errno.ENXIO):
                raise
            print(f"Drive disconnected on sync ({exc}). Checking running image.", file=sys.stderr)
    finally:
        os.close(directory)
    paths = wait_for(ports, port)
    print("Enumerated:", *paths, flush=True)
    # sysfs may appear before udev has assigned the dialout group.
    deadline = time.monotonic() + 5
    while not os.access(paths[0], os.R_OK | os.W_OK) and time.monotonic() < deadline:
        time.sleep(0.1)
    with connect(paths[0]) as console:
        status = identify(console)
        require(f"rev={revision} image={variant}" in status, "Running firmware differs from build")


def connect(path, baud=115200):
    return serial.Serial(path, baud, timeout=0.1, write_timeout=3, exclusive=True)


def receive(stream, expected, timeout=3):
    deadline = time.monotonic() + timeout
    data = bytearray()
    while time.monotonic() < deadline:
        data.extend(stream.read(min(4096, stream.in_waiting or 1)))
        clean = re.sub(rb"\x1b\[[0-9;?]*[a-zA-Z]", b"", data)
        complete = "uart:~$" not in expected or clean.rstrip().endswith(b"uart:~$")
        if complete and all(needle.encode() in clean for needle in expected):
            return clean.decode(errors="replace")
        require(len(data) < 65536, "Unbounded console output")
    raise RuntimeError(f"Expected {expected}, received {bytes(data[-600:])!r}")


def command(console, text, *expected):
    console.reset_input_buffer()
    console.write((text + "\r").encode())
    return receive(console, (*expected, "uart:~$"))


def identify(console):
    console.write(b"\r")
    receive(console, ["uart:~$"])
    status = command(console, "status", "usb=configured", "UART1 dtr=")
    require("UART Debug Probe " in status or "tznprobe " in status, "Unexpected probe identity")
    print(status.strip(), flush=True)
    return status


def exchange(path, index, baud, count, read_delay=0):
    payload = bytes((n * 37 + index * 83) % 256 for n in range(count))
    with connect(path, baud) as uart, ThreadPoolExecutor(max_workers=1) as writer:
        time.sleep(0.15)
        uart.write_timeout = 3 + read_delay + count * 12 / baud
        deadline = time.monotonic() + uart.write_timeout
        sent = writer.submit(uart.write, payload)
        time.sleep(read_delay)
        result = bytearray()
        while len(result) < count and time.monotonic() < deadline:
            result.extend(uart.read(count - len(result)))
        require(sent.result() == count, f"UART{index}: short host write")
        require(result == payload, f"UART{index} at {baud}: mismatch ({len(result)}/{count} bytes)")
        require(not uart.read(1), f"UART{index}: extra bytes")
    print(f"UART{index} {baud} baud: {count} bytes matched", flush=True)


def led_state(status):
    match = re.search(r"led=(on|off) pulses=(\d+) errors=0 rc=0\b", status)
    require(match, f"Missing or failed CYW43 LED status: {status}")
    return match[1], int(match[2])


def check_blink(console, start):
    # The GPIO driver caches its output. Check successful transactions and
    # mode transitions here. Timing is checked separately in native_sim.
    deadline = time.monotonic() + 4.5
    seen = set()
    while time.monotonic() < deadline:
        level, pulses = led_state(command(console, "status", "mode=external"))
        seen.add(level)
        if pulses - start >= 7 and seen == {"on", "off"} and level == "on":
            print(f"CYW43 accepted {pulses - start} pulses including pattern restart")
            return
        time.sleep(0.04)
    raise RuntimeError("LED failed to repeat the loopback pattern")


def check_off(console):
    deadline = time.monotonic() + 1
    while time.monotonic() < deadline:
        level, pulses = led_state(command(console, "status", "mode=live"))
        if level == "off":
            # Outlast the 900 ms gap between patterns.
            time.sleep(1.2)
            require(
                led_state(command(console, "status", "mode=live")) == ("off", pulses),
                "LED restarted in live mode",
            )
            return
        time.sleep(0.02)
    raise RuntimeError("LED failed to stop")


def exercise(paths, wired):
    # Start with both links open so a console dependency is visible after reset.
    with connect(paths[1]) as first, connect(paths[2], 57600) as second:
        time.sleep(0.1)
        first.write(b"x" * 43)
        second.write(b"y" * 57)
        time.sleep(0.15)
        with connect(paths[0]) as console:
            status = identify(console)
            level, start = led_state(status)
            require(level == "off", "LED active in live mode")
            require(status.count("dtr=1 active=1") == 2, "Bridge failed to start")
            stats = command(console, "stats", "UART0 tx=", "UART1 tx=")
            for i, n in enumerate((43, 57)):
                sent = re.search(rf"UART{i} tx=(\d+)", stats)
                require(sent and int(sent[1]) >= n, "Pre-console TX missing")
            first.bytesize = 7
            first.parity = serial.PARITY_EVEN
            first.stopbits = serial.STOPBITS_TWO
            command(console, "status", "UART0 dtr=1 active=1 baud=115200 format=7E2")
    with connect(paths[0]) as console:
        identify(console)
        command(console, "loopback invalid", "Expected on or off")
        command(console, "stats reset", "Counters reset")
        command(console, "selftest on", "selftest enabled")
        try:
            command(console, "loopback on", "Mode change failed")
            require(
                led_state(command(console, "status", "mode=internal")) == ("off", start),
                "LED active during selftest",
            )
            with ThreadPoolExecutor(max_workers=2) as pool:
                total = 0
                for rates, count, delay in [
                    ((9600, 38400), 512, 0),
                    ((115200, 115200), 65536, 0),
                    ((230400, 115200), 4096, 0),
                    ((115200, 115200), 16384, 1.6),
                ]:
                    total += count
                    tasks = [
                        pool.submit(exchange, paths[i + 1], i, rate, count, delay)
                        for i, rate in enumerate(rates)
                    ]
                    for task in tasks:
                        task.result()
            with ExitStack() as stack:
                uarts = [stack.enter_context(connect(p)) for p in paths[1:]]
                uarts[0].dtr = False
                uarts[1].baudrate = 57600
                command(
                    console, "status", "UART0 dtr=0 active=0", "UART1 dtr=1 active=1 baud=57600"
                )
                uarts[0].dtr = True
                command(console, "status", "UART0 dtr=1 active=1")
            stats = command(console, "stats", *(f"UART{i} tx={total} rx={total}" for i in range(2)))
            print(stats.strip(), flush=True)
            require(
                stats.count("overflow=0 framing=0 errors=0 rejected=0") == 2
                and stats.count("discarded=0") == 2,
                "Unexpected UART errors",
            )
        finally:
            command(console, "selftest off", "selftest disabled")
        require(
            led_state(command(console, "status", "mode=live")) == ("off", start),
            "LED pulsed during selftest",
        )
        try:
            outcome = "UART Debug Probe Loopback" if wired else "ERROR (ret=-116)"
            command(console, "loopback on", f"UART0: {outcome}", f"UART1: {outcome}")
            check_blink(console, start)
        finally:
            command(console, "loopback off", "loopback disabled")
        check_off(console)
        # Drop console DTR during another run to exercise automatic cancellation.
        command(console, "loopback on", f"UART0: {outcome}", f"UART1: {outcome}")
        command(console, "status", "mode=external", "led=")
    time.sleep(0.15)
    with connect(paths[0]) as console:
        identify(console)
        check_off(console)
        if wired:
            for i, path in enumerate(paths[1:]):
                exchange(path, i, 115200, 4096)
        print("Hardware tests passed. External wiring:", "verified" if wired else "not fitted")


def dispatch(args, out):
    if args.cmd == "devices":
        devices()
        return
    if args.cmd == "flash":
        flash(out, args.port, args.guarded)
        return
    paths = ports(args.port)
    if args.cmd == "bootsel":
        with connect(paths[0]) as console:
            identify(console)
            console.write(b"bootsel\r")
            print("ROM mounted:", wait_for(mountpoint, args.port))
    else:
        exercise(paths, args.wired)
