#!/usr/bin/env python3
"""
Automated UART bridge validation for the UART Debug Probe composite CDC-ACM setup.

This script exercises both CDC ACM data interfaces (UART bridges) and the console
control channel to verify:

1. Regular bridge mode: each ACM bridge (ACM1 ↔ UART0, ACM2 ↔ UART1) echoes data
   back when loopback mode is disabled (hardware TX/RX jumpers provide the echo).
2. Loopback diagnostics: enabling loopback via the console produces the expected
   diagnostic prints for both UARTs.

Usage examples:
    python3 scripts/test_uart_bridges.py
    python3 scripts/test_uart_bridges.py --console /dev/ttyACM0 --uart0 /dev/ttyACM1 --uart1 /dev/ttyACM2

Requirements:
    pip install pyserial
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path
from typing import Iterable, Optional, Sequence

try:
    import serial  # type: ignore
    from serial.tools import list_ports  # type: ignore
except ImportError as exc:  # pragma: no cover
    raise SystemExit(
        "pyserial is required for scripts/test_uart_bridges.py. "
        "Install it with `pip install pyserial`."
    ) from exc


DEFAULT_BAUD = 115200
DEFAULT_TIMEOUT = 6.0
DEFAULT_WAIT_TIMEOUT = 15.0
SERIAL_READ_TIMEOUT = 0.5

REGULAR_MESSAGES = {
    "uart0": "UART0 regular bridge verification\n",
    "uart1": "UART1 regular bridge verification\n",
}

LOOPBACK_NEEDLES = [
    "Loopback test mode enabled",
    "UART0: UART Debug Probe Loopback",
    "UART1: UART Debug Probe Loopback",
]


def iter_acm_ports() -> Iterable[str]:
    """Yield candidate /dev/ttyACM* device paths in sorted order."""
    ports = sorted(
        port.device
        for port in list_ports.comports()
        if port.device and Path(port.device).name.startswith("ttyACM")
    )
    yield from ports


def wait_for_min_ports(min_ports: int, timeout: float) -> list[str]:
    """Block until at least *min_ports* ACM ports appear or timeout expires."""
    deadline = time.monotonic() + timeout
    snapshot: list[str] = []
    while time.monotonic() < deadline:
        snapshot = list(iter_acm_ports())
        if len(snapshot) >= min_ports:
            return snapshot
        time.sleep(0.25)
    return snapshot


def read_until_contains(
    ser: serial.Serial,
    needle: str,
    deadline: float,
    label: str,
) -> bool:
    """Read lines until *needle* is observed or deadline passes."""
    needle_lower = needle.lower()
    while time.monotonic() < deadline:
        line = ser.readline().decode(errors="ignore").strip()
        if not line:
            continue
        print(f"[{label}] {line}")
        if needle_lower in line.lower():
            return True
    return False


def read_multiple_needles(
    ser: serial.Serial,
    needles: Sequence[str],
    timeout: float,
    label: str,
) -> bool:
    """Wait for each needle sequentially within *timeout* seconds each."""
    for needle in needles:
        deadline = time.monotonic() + timeout
        if not read_until_contains(ser, needle, deadline, label):
            return False
    return True


def exercise_console_command(
    ser: serial.Serial,
    command: str,
    timeout: float,
    expect_any_of: Sequence[str],
    label: str = "CONSOLE",
) -> None:
    """Send *command* and ensure one of *expect_any_of* substrings is observed."""
    ser.write(command.encode("utf-8") + b"\n")
    ser.flush()
    deadline = time.monotonic() + timeout
    expect_lower = [needle.lower() for needle in expect_any_of]
    while time.monotonic() < deadline:
        line = ser.readline().decode(errors="ignore").strip()
        if not line:
            continue
        print(f"[{label}] {line}")
        lower_line = line.lower()
        if any(needle in lower_line for needle in expect_lower):
            return
    raise RuntimeError(
        f"Timed out waiting for acknowledgement after '{command}'. "
        f"Expected one of: {expect_any_of}"
    )


def detect_console_port(
    ports: Sequence[str],
    baudrate: int,
    timeout: float,
) -> Optional[str]:
    """Try to identify the console CDC ACM port by probing loopback commands."""
    for port in ports:
        try:
            with serial.Serial(
                port,
                baudrate,
                timeout=SERIAL_READ_TIMEOUT,
                write_timeout=SERIAL_READ_TIMEOUT,
            ) as ser:
                ser.dtr = True
                ser.reset_input_buffer()
                ser.write(b"loopback off\n")
                ser.flush()
                deadline = time.monotonic() + timeout
                while time.monotonic() < deadline:
                    line = ser.readline().decode(errors="ignore").strip()
                    if not line:
                        continue
                    if "loopback test mode" in line.lower():
                        print(f"[INFO] Detected console at {port}")
                        return port
        except serial.SerialException as err:
            print(f"[WARN] Failed to probe {port}: {err}")
            continue
    return None


def exercise_regular_bridge(
    port: str,
    baudrate: int,
    payload: str,
    timeout: float,
    label: str,
) -> None:
    """Send *payload* over *port* and verify that it is echoed back."""
    print(f"[INFO] Testing regular bridge on {port} ({label})")
    with serial.Serial(
        port,
        baudrate,
        timeout=SERIAL_READ_TIMEOUT,
        write_timeout=SERIAL_READ_TIMEOUT,
    ) as ser:
        ser.dtr = True
        ser.reset_input_buffer()
        ser.reset_output_buffer()
        time.sleep(0.3)
        ser.write(payload.encode("utf-8"))
        ser.flush()

        deadline = time.monotonic() + timeout
        received = ""
        while time.monotonic() < deadline and payload not in received:
            chunk = ser.read(ser.in_waiting or 1).decode(errors="ignore")
            if chunk:
                received += chunk
        normalized_expected = payload.replace("\r", "").strip("\n")
        normalized_received = received.replace("\r", "").strip("\n")
        if normalized_expected not in normalized_received:
            raise RuntimeError(
                f"{label}: Echo verification failed. Received data: {received!r}"
            )
    print(f"[PASS] {label} bridge echoed payload successfully.")


def run_validation(
    console_port: str,
    uart0_port: str,
    uart1_port: str,
    baudrate: int,
    timeout: float,
) -> None:
    """Coordinate console loopback toggling and UART bridge checks."""
    print(f"[INFO] Using console port: {console_port}")
    print(f"[INFO] Using UART0 bridge port: {uart0_port}")
    print(f"[INFO] Using UART1 bridge port: {uart1_port}")

    with serial.Serial(
        console_port,
        baudrate,
        timeout=SERIAL_READ_TIMEOUT,
        write_timeout=SERIAL_READ_TIMEOUT,
    ) as console:
        console.dtr = True
        console.reset_input_buffer()

        # Ensure loopback is disabled to start.
        exercise_console_command(
            console,
            "loopback off",
            timeout,
            (
                "Loopback test mode disabled",
                "Loopback test mode is already disabled",
            ),
        )

        # Regular bridge verification on both UARTs.
        exercise_regular_bridge(uart0_port, baudrate, REGULAR_MESSAGES["uart0"], timeout, "UART0")
        exercise_regular_bridge(uart1_port, baudrate, REGULAR_MESSAGES["uart1"], timeout, "UART1")

        # Enable loopback diagnostics and look for the expected messages.
        exercise_console_command(
            console,
            "loopback on",
            timeout,
            ("Loopback test mode enabled",),
        )
        if not read_multiple_needles(console, LOOPBACK_NEEDLES[1:], timeout, "CONSOLE"):
            raise RuntimeError("Loopback diagnostics did not produce expected UART reports.")

        # Disable loopback to leave the system in bridge mode.
        exercise_console_command(
            console,
            "loopback off",
            timeout,
            ("Loopback test mode disabled",),
        )

    print("[PASS] UART bridge validation completed successfully.")


def parse_args(argv: Sequence[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Validate UART bridges for the UART Debug Probe composite CDC ACM device."
    )
    parser.add_argument(
        "--console",
        help="Console CDC ACM device (auto-detected if omitted).",
    )
    parser.add_argument(
        "--uart0",
        help="CDC ACM device corresponding to UART0 bridge (auto-detected if omitted).",
    )
    parser.add_argument(
        "--uart1",
        help="CDC ACM device corresponding to UART1 bridge (auto-detected if omitted).",
    )
    parser.add_argument(
        "--baudrate",
        type=int,
        default=DEFAULT_BAUD,
        help=f"Serial baudrate for all ports (default: {DEFAULT_BAUD})",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT,
        help=f"Seconds to wait for each expected message (default: {DEFAULT_TIMEOUT})",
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
    return parser.parse_args(argv)


def main(argv: Sequence[str]) -> int:
    args = parse_args(argv)

    candidate_ports = wait_for_min_ports(3, args.wait_timeout)
    if len(candidate_ports) < 3:
        print(
            f"Expected at least 3 /dev/ttyACM* ports, found {len(candidate_ports)}: {candidate_ports}",
            file=sys.stderr,
        )
        return 2

    console_port = args.console
    uart0_port = args.uart0
    uart1_port = args.uart1

    if console_port is None:
        console_port = detect_console_port(candidate_ports, args.baudrate, args.timeout)
        if console_port is None:
            print(
                "Unable to auto-detect the console CDC ACM interface. "
                "Specify it explicitly with --console.",
                file=sys.stderr,
            )
            return 3

    remaining = [port for port in candidate_ports if port != console_port]

    if uart0_port is None or uart1_port is None:
        if len(remaining) < 2:
            print(
                "Unable to determine UART bridge ports automatically. "
                "Specify them explicitly with --uart0 and --uart1.",
                file=sys.stderr,
            )
            return 4
        remaining.sort()
        if uart0_port is None:
            uart0_port = remaining[0]
        if uart1_port is None:
            uart1_port = remaining[1]

    try:
        run_validation(console_port, uart0_port, uart1_port, args.baudrate, args.timeout)
    except (RuntimeError, serial.SerialException) as err:
        print(f"UART bridge validation FAILED: {err}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except KeyboardInterrupt:  # pragma: no cover
        print("Interrupted by user", file=sys.stderr)
        sys.exit(130)
