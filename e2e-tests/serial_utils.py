"""Shared helpers for serial-based end-to-end tests."""

from __future__ import annotations

import re
import time
from pathlib import Path
from typing import Iterable, List

try:
    from serial.tools import list_ports  # type: ignore
except ImportError:  # pragma: no cover - surfaced by callers
    list_ports = None
    PY_SERIAL_AVAILABLE = False
else:
    PY_SERIAL_AVAILABLE = True

ANSI_ESCAPE_RE = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
CONSOLE_PROMPT = "uart:~$ "


def iter_acm_ports() -> Iterable[str]:
    """Yield sorted /dev/ttyACM* device paths."""
    if not PY_SERIAL_AVAILABLE or list_ports is None:
        return []
    ports = sorted(
        port.device
        for port in list_ports.comports()
        if port.device and Path(port.device).name.startswith("ttyACM")
    )
    yield from ports


def wait_for_min_ports(min_ports: int, timeout: float, poll_interval: float = 0.25) -> List[str]:
    """Collect CDC ACM port paths until *min_ports* observed or *timeout* expires."""
    if not PY_SERIAL_AVAILABLE or list_ports is None:
        return []
    deadline = time.monotonic() + timeout
    snapshot: List[str] = []
    while time.monotonic() < deadline:
        snapshot = list(iter_acm_ports())
        if len(snapshot) >= min_ports:
            return snapshot
        time.sleep(poll_interval)
    return snapshot


def strip_console_artifacts(line: str, *, drop_prompt: bool = True) -> str:
    """Remove ANSI escapes and optional Zephyr shell prompt prefix from *line*."""
    cleaned = ANSI_ESCAPE_RE.sub("", line).strip()
    if not cleaned:
        return ""
    if drop_prompt and cleaned.startswith(CONSOLE_PROMPT):
        cleaned = cleaned[len(CONSOLE_PROMPT) :]
    return cleaned.strip()
