#!/usr/bin/env python3
"""
End-to-end loopback regression test for the UART Debug Probe firmware.

This script opens the USB CDC ACM port exposed by the Pico W firmware, enables
loopback mode, waits for at least one pair of UART0/UART1 loopback messages,
then disables the mode again. It exits with status 0 on success and non-zero
otherwise.

Requirements:
    pip install pyserial
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path
from typing import Optional

try:
    import serial  # type: ignore
except ImportError as exc:  # pragma: no cover - exercised via CLI invocation.
    raise SystemExit(
        "pyserial is required for scripts/test_loopback.py. "
        "Install it with `pip install pyserial`."
    ) from exc


DEFAULT_BAUDRATE = 115200
DEFAULT_TIMEOUT = 20.0
DEFAULT_CYCLES = 1


def auto_detect_port() -> Optional[str]:
    """Return the first /dev/ttyACM* path if available."""
    candidates = sorted(Path("/dev").glob("ttyACM*"))
    return str(candidates[0]) if candidates else None


def read_until(
    ser: serial.Serial,
    needle: str,
    deadline: float,
    skip_uart_output: bool = False,
) -> bool:
    """Consume lines until `needle` is seen or the deadline passes."""
    needle_lower = needle.lower()
    while time.monotonic() < deadline:
        line = ser.readline().decode(errors="ignore").strip()
        if not line:
            continue
        # Strip ANSI escape sequences (VT100 codes)
        import re
        line = re.sub(r'\x1b\[[0-9;]*[a-zA-Z]', '', line)
        line = line.strip()
        if not line:
            continue
        # Strip shell prompt prefix if present
        if line.startswith("uart:~$ "):
            line = line[8:]  # Remove "uart:~$ " (8 characters)
        # Skip empty prompts
        if line == "uart:~$":
            continue
        # Skip common echoed shell commands
        if line in ("loopback on", "loopback off", "loopback", "help"):
            continue
        # Optionally skip UART loopback output when waiting for acknowledgments
        if skip_uart_output and (line.startswith("UART0:") or line.startswith("UART1:")):
            continue
        print(f"[SERIAL] {line}")
        if needle_lower in line.lower():
            return True
    return False


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Automate UART loopback verification over USB CDC."
    )
    parser.add_argument(
        "--port",
        help="Explicit serial device (default: auto-detect /dev/ttyACM*)",
    )
    parser.add_argument(
        "--baudrate",
        type=int,
        default=DEFAULT_BAUDRATE,
        help=f"Serial baudrate (default: {DEFAULT_BAUDRATE})",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=DEFAULT_TIMEOUT,
        help=f"Seconds to wait for each expected output (default: {DEFAULT_TIMEOUT})",
    )
    parser.add_argument(
        "--cycles",
        type=int,
        default=DEFAULT_CYCLES,
        help=f"Number of loopback report cycles to observe (default: {DEFAULT_CYCLES})",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)

    port = args.port or auto_detect_port()
    if port is None:
        print("No /dev/ttyACM* device detected. Specify --port explicitly.", file=sys.stderr)
        return 2

    print(f"Connecting to {port} @ {args.baudrate} baud")
    with serial.Serial(
        port,
        args.baudrate,
        timeout=0.5,
        write_timeout=0.5,
    ) as ser:
        # Ensure DTR is asserted so the firmware sees the connection.
        ser.dtr = True
        time.sleep(0.2)  # Allow device to settle
        ser.reset_input_buffer()
        
        # Send a newline to get a fresh prompt
        ser.write(b"\n")
        ser.flush()
        time.sleep(0.2)

        # First ensure loopback is disabled to start from a known state
        ser.write(b"loopback off\n")
        ser.flush()
        # Wait for and consume the "disabled" or "already disabled" response (skip UART output)
        read_until(ser, "Loopback test mode", time.monotonic() + 3.0, skip_uart_output=True)

        # Now enable loopback
        ser.write(b"loopback on\n")
        ser.flush()

        # Wait for "enabled" or "already enabled" response (skip UART output)
        if not read_until(ser, "Loopback test mode", time.monotonic() + 5.0, skip_uart_output=True):
            print("Loopback enable acknowledgement not observed.", file=sys.stderr)
            return 4

        for cycle in range(args.cycles):
            cycle_deadline = time.monotonic() + args.timeout
            if not read_until(ser, "UART0: UART Debug Probe Loopback", cycle_deadline):
                print(f"Timed out waiting for UART0 loopback (cycle {cycle + 1}).", file=sys.stderr)
                return 5
            if not read_until(ser, "UART1: UART Debug Probe Loopback", cycle_deadline):
                print(f"Timed out waiting for UART1 loopback (cycle {cycle + 1}).", file=sys.stderr)
                return 6

        ser.write(b"loopback off\n")
        ser.flush()

        if not read_until(ser, "Loopback test mode disabled", time.monotonic() + 5.0):
            print("Loopback disable acknowledgement not observed.", file=sys.stderr)
            return 7

        print("Loopback test PASSED.")
        return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
