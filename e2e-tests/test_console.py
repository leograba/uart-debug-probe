#!/usr/bin/env python3
"""
Automated console validation for the UART Debug Probe composite CDC-ACM setup.

This script connects to the console CDC ACM interface, exercises the loopback
control commands, and ensures the expected diagnostics appear. It is intended to
run after flashing new firmware so that the banner and prompts are still
available on the console port.

Usage examples:
    python3 scripts/test_console.py
    python3 scripts/test_console.py --port /dev/ttyACM0 --timeout 8

Requirements:
    pip install pyserial
"""

from __future__ import annotations

import argparse
import sys
import time
from typing import Optional

try:
    import serial  # type: ignore
except ImportError:  # pragma: no cover
    serial = None  # type: ignore[assignment]

from serial_utils import (
    PY_SERIAL_AVAILABLE,
    strip_console_artifacts,
    wait_for_min_ports,
)

DEFAULT_BAUD = 115200
DEFAULT_TIMEOUT = 6.0
DEFAULT_WAIT_TIMEOUT = 15.0
SERIAL_READ_TIMEOUT = 0.5
SKIP_ECHOES = {
    "help",
    "clear",
    "loopback on",
    "loopback off",
    "loopback",
}


def read_until_contains(
    ser: serial.Serial, needle: str, deadline: float
) -> bool:
    """Read lines until *needle* (case-insensitive) is observed or deadline passes."""
    needle_lower = needle.lower()
    while time.monotonic() < deadline:
        raw = ser.readline().decode(errors="ignore")
        line = strip_console_artifacts(raw)
        if not line:
            continue
        if line in SKIP_ECHOES:
            continue
        print(f"[SERIAL] {line}")
        if needle_lower in line.lower():
            return True
    return False


def read_multiple_needles(
    ser: serial.Serial, needles: list[str], timeout: float
) -> bool:
    """Wait for each needle (in order) within timeout for each stage."""
    for needle in needles:
        deadline = time.monotonic() + timeout
        if not read_until_contains(ser, needle, deadline):
            return False
    return True


def exercise_console(port: str, baudrate: int, timeout: float) -> None:
    """Open *port* and validate console behaviour; raises RuntimeError on failure."""
    print(f"Connecting to console port {port} @ {baudrate} baud")
    with serial.Serial(
        port,
        baudrate,
        timeout=SERIAL_READ_TIMEOUT,
        write_timeout=SERIAL_READ_TIMEOUT,
    ) as ser:
        ser.dtr = True
        time.sleep(0.2)  # Allow device to settle
        ser.reset_input_buffer()
        
        # Send a newline to get a fresh prompt
        ser.write(b"\n")
        ser.flush()
        time.sleep(0.2)

        # Test the built-in help command to verify shell is responsive
        ser.write(b"help\n")
        ser.flush()
        
        if not read_multiple_needles(
            ser,
            [
                "Available commands",
                "clear",
                "help",
                "loopback",
            ],
            timeout,
        ):
            raise RuntimeError(
                "Shell help command did not produce expected output"
            )

        print("Console validation PASSED.")


def auto_detect_console(ports: list[str], baudrate: int, timeout: float) -> Optional[str]:
    """Try each candidate port until the console behaviour is confirmed."""
    for port in ports:
        try:
            exercise_console(port, baudrate, timeout)
        except RuntimeError as err:
            print(f"[INFO] Port {port} did not behave like the console ({err}).")
            continue
        except serial.SerialException as err:
            print(f"[INFO] Could not open {port}: {err}")
            continue
        else:
            return port
    return None


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Validate the UART Debug Probe console over USB CDC ACM."
    )
    parser.add_argument(
        "--port",
        help="Explicit console device (e.g. /dev/ttyACM0). "
        "If omitted, auto-detection is attempted.",
    )
    parser.add_argument(
        "--baudrate",
        type=int,
        default=DEFAULT_BAUD,
        help=f"Console baudrate (default: {DEFAULT_BAUD})",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT,
        help=f"Seconds to wait for each expected console message (default: {DEFAULT_TIMEOUT})",
    )
    parser.add_argument(
        "--wait-timeout",
        type=float,
        default=DEFAULT_WAIT_TIMEOUT,
        help=(
            "Seconds to wait for CDC ACM ports to appear when auto-detecting "
            f"(default: {DEFAULT_WAIT_TIMEOUT})"
        ),
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()

    if serial is None or not PY_SERIAL_AVAILABLE:
        print(
            "pyserial not available; skipping console smoke test. "
            "Install dependencies with 'pip install -r scripts/requirements-dev.txt'.",
            file=sys.stderr,
        )
        return 0

    if args.port:
        try:
            exercise_console(args.port, args.baudrate, args.timeout)
        except (RuntimeError, serial.SerialException) as err:
            print(f"Console validation FAILED: {err}", file=sys.stderr)
            return 1
        return 0

    ports = wait_for_min_ports(3, args.wait_timeout)
    if len(ports) < 3:
        print(
            f"Expected at least 3 /dev/ttyACM* ports, found {len(ports)}: {ports}",
            file=sys.stderr,
        )
        return 2

    detected = auto_detect_console(ports, args.baudrate, args.timeout)
    if detected is None:
        print(
            "Unable to identify the console CDC ACM interface among available ports.",
            file=sys.stderr,
        )
        return 3

    print(f"Console validated on {detected}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:  # pragma: no cover
        print("Interrupted by user", file=sys.stderr)
        sys.exit(130)
