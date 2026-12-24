"""Build and exercise temporary Zephyr USB experiments on an unwired ESP32-S3."""

import os
import re
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path

BOARD = "esp32s3_devkitc/esp32s3/procpu"
BUILDS = {
    "guard": (),
    "dual": ("EXTRA_CONF_FILE=dual.conf", "EXTRA_DTC_OVERLAY_FILE=dual.overlay"),
    "reduced": (
        "EXTRA_CONF_FILE=dual.conf",
        "EXTRA_DTC_OVERLAY_FILE=dual.overlay;third.overlay",
        "REDUCED_CDC=ON",
    ),
    "mux": ("EXTRA_CONF_FILE=dual.conf", "EXTRA_DTC_OVERLAY_FILE=mux.overlay", "MUX=ON"),
    "bulk": ("EXTRA_CONF_FILE=bulk.conf", "BULK=ON"),
}


def build(run, root, workspace, variant):
    run(
        "west",
        "build",
        "-p",
        "always",
        "-b",
        BOARD,
        "-d",
        root / "out" / f"lab40-{variant}",
        root / "experiments/s3",
        "--",
        f"-DWEST_TOPDIR={workspace}",
        *(f"-D{setting}" for setting in BUILDS[variant]),
        cwd=workspace,
    )


def identify(port, root=Path("/sys/bus/usb/devices")):
    if not re.fullmatch(r"[0-9]+-[0-9]+(?:\.[0-9]+)*", port):
        raise ValueError("Provide a physical USB path")
    device = root / port
    if tuple(
        (device / name).read_text().strip() for name in ("idVendor", "idProduct", "product")
    ) != ("1209", "0001", "S3 transport experiment"):
        raise RuntimeError("Expected the temporary S3 lab image on the selected USB path")
    return int((device / "busnum").read_text()), int((device / "devnum").read_text())


def exchange(stream, data, expected):
    if stream.write(data) != len(data) or stream.read(len(expected)) != expected:
        raise RuntimeError("Short or corrupted USB loopback")


def exercise(stream, mux):
    for seq in range(64):
        if mux:
            for channel in range(3):
                data = bytes([channel, seq]) + os.urandom(62)
                exchange(stream, data, data)
            query = bytes([3, seq]) + bytes(62)
            exchange(stream, query, query[:2] + bytes([7]) + bytes(61))
        else:
            data = os.urandom(256)
            exchange(stream, data, data)


def raw(identity, bulk):
    import usb.core
    import usb.util

    (dev,) = (
        d
        for d in usb.core.find(find_all=True, idVendor=0x1209, idProduct=1)
        if (d.bus, d.address) == identity
    )
    dev.default_timeout = 1500
    try:
        for _ in range(128):
            if bytes(dev.ctrl_transfer(0xC0, 0x51, 0, 0, 1)) != b"\x07":
                raise RuntimeError("Three UART internal loopback checks did not all pass")
            data = os.urandom(64)
            if bulk:
                count = dev.write(1, data)
                answer = dev.read(0x81, 64)
            else:
                count = dev.ctrl_transfer(0x40, 0x51, 0, 1, data)
                answer = dev.ctrl_transfer(0xC0, 0x51, 0, 1, 64)
            if count != 64 or bytes(answer) != data:
                raise RuntimeError("Raw USB echo mismatch")
    finally:
        usb.util.dispose_resources(dev)


def verify(port, variant, raw_usb=False):
    import serial

    if variant not in BUILDS or variant == "guard":
        raise ValueError("Choose a USB transport image")
    identity = identify(port)
    expected = os.environ.get("TZNPROBE_LAB_SERIAL", "").lower()
    device = Path("/sys/bus/usb/devices") / port
    if not expected or (device / "serial").read_text().strip().lower() != expected:
        raise RuntimeError("Set TZNPROBE_LAB_SERIAL to the verified experimental USB serial")
    count = {"mux": 1, "dual": 2, "reduced": 3, "bulk": 0}[variant]
    base = Path("/sys/bus/usb/devices")
    with ExitStack() as stack:
        streams = []
        paths = list(base.glob(f"{port}:*/tty/ttyACM*"))
        if len(paths) != count:
            raise RuntimeError(f"Expected {count} CDC interfaces, found {len(paths)}")
        for path in sorted(paths):
            if (
                identify(port) != identity
                or path.resolve() != (Path("/sys/class/tty") / path.name).resolve()
            ):
                raise RuntimeError("USB mapping changed")
            streams.append(
                stack.enter_context(
                    serial.Serial(
                        "/dev/" + path.name, 115200, timeout=2, write_timeout=2, exclusive=True
                    )
                )
            )
            if identify(port) != identity:
                raise RuntimeError("USB mapping changed during open")
            streams[-1].reset_input_buffer()
        start = time.monotonic()
        with ThreadPoolExecutor(max_workers=4) as pool:
            tasks = [pool.submit(exercise, stream, variant == "mux") for stream in streams]
            if raw_usb or variant == "bulk":
                tasks.append(pool.submit(raw, identity, variant == "bulk"))
            for task in tasks:
                task.result()
        if identify(port) != identity:
            raise RuntimeError("USB device changed")
        print(f"{variant} passed {len(tasks)} checks in {time.monotonic() - start:.2f}s")


if __name__ == "__main__":
    import sys

    verify(sys.argv[2], sys.argv[1], sys.argv[3] == "1")
