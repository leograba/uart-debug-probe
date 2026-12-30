"""The public firmware format and release gate. Uses only the standard library."""

import hashlib
import json
import os
import re
import shutil
import struct
from pathlib import Path

BOARD = "rpi_pico/rp2040/w"
BASE = 0x10000000
LIMIT = 0x1FC000  # Last 16 KiB hold the pairing and boot seed.
FAMILY = 0xE48BFF56
VERSION = ".".join(
    re.findall(
        r"(?:VERSION_MAJOR|VERSION_MINOR|PATCHLEVEL) = (\d+)",
        (Path(__file__).resolve().parents[1] / "app/VERSION").read_text(),
    )
)
EVALUATION = (
    (Path(__file__).resolve().parents[1] / "crates/tznprobe-firmware/FIRMWARE-EVALUATION.txt")
    .read_text()
    .strip()
)
NAME = f"tznprobe-firmware-v{VERSION}-pico-w"
FILES = [NAME + ".uf2", NAME + ".json", "FIRMWARE-NOTICES.txt"]


def validate_uf2(data):
    if not (0 < len(data) <= LIMIT * 2 and len(data) % 512 == 0):
        raise RuntimeError("Bad UF2 size")
    for n in range(len(data) // 512):
        expected = (
            0x0A324655,
            0x9E5D5157,
            0x2000,
            BASE + 256 * n,
            256,
            n,
            len(data) // 512,
            FAMILY,
        )
        if (
            struct.unpack_from("<8I", data, n * 512) != expected
            or struct.unpack_from("<I", data, n * 512 + 508)[0] != 0x0AB16F30
        ):
            raise RuntimeError(f"Not a contiguous RP2040 UF2 at block {n}")
    return b"".join(data[i + 32 : i + 288] for i in range(0, len(data), 512))


def describe(data, variant, commit, revision):
    payload = validate_uf2(data)
    marker = f"TZNPROBE-UF2/1|{BOARD}|{variant}|{VERSION}|{revision}|1|END\0".encode()
    if payload.count(marker) != 1 or payload.count(b"TZNPROBE-UF2/") != 1:
        raise ValueError("Firmware identity does not match the build")
    return {
        "schema": 1,
        "board": BOARD,
        "version": VERSION,
        "variant": variant,
        "family": FAMILY,
        "revision": revision,
        "commit": commit,
        "size": len(data),
        "start": BASE,
        "end_exclusive": BASE + len(payload),
        "pairing_layout": 1,
        "sha256": hashlib.sha256(data).hexdigest(),
        "hosts": ">=4.0.0, <5.0.0",
    }


def verify(folder, commit=None):
    data = (folder / FILES[0]).read_bytes()
    meta = json.loads((folder / FILES[1]).read_text())
    source = meta["commit"]
    if not re.fullmatch("[0-9a-f]{40}", source) or (commit and source != commit):
        raise ValueError("Unexpected firmware commit")
    if meta != describe(data, "normal", source, source[:12]):
        raise ValueError("Wrong firmware metadata or checksum")
    if not (folder / FILES[2]).read_bytes().strip():
        raise ValueError("Missing firmware notices")
    return meta


def package(folder):
    """Publish only a validated normal build from this checkout."""
    built = Path("out/normal/zephyr")
    folder.mkdir(exist_ok=True)
    for ext, name in zip(("uf2", "json"), FILES[:2], strict=True):
        shutil.copyfile(built / f"zephyr.{ext}", folder / name)
    s3 = Path("out/s3-normal/zephyr")
    check_esp_identity(s3, publish=os.environ.get("GITHUB_EVENT_NAME") == "push")
    for ext, name in zip(("bin", "json"), ESP_FILES, strict=True):
        shutil.copyfile(s3 / f"zephyr.{ext}", folder / name)
    verify_esp(folder, os.environ["GITHUB_SHA"])
    ws = Path(".probe/ws")
    texts = [
        EVALUATION,
        "ESP32-S3 test ID terms: https://pid.codes/1209/0001/",
        "tznprobe firmware for the original Raspberry Pi Pico W (RP2040) and ESP32-S3 N16R8",
        "Third-party notices and license texts for this firmware build.",
    ]
    for label, file in [
        ("Espressif HAL", "modules/hal/espressif/LICENSE"),
        ("Espressif radio libraries", "modules/hal/espressif/zephyr/blobs/license.txt"),
        ("Xtensa HAL", "modules/hal/xtensa/LICENSE"),
        ("Zephyr RTOS", "zephyr/LICENSE"),
        ("Arm CMSIS", "modules/hal/cmsis_6/LICENSE"),
        ("Raspberry Pi Pico SDK", "modules/hal/rpi_pico/LICENSE.TXT"),
        ("Mbed TLS", "modules/crypto/mbedtls/LICENSE"),
        ("TF-PSA Crypto", "modules/crypto/tf-psa-crypto/LICENSE"),
        ("Infineon HAL", "modules/hal/infineon/License.txt"),
        ("Infineon RTOS abstraction", "modules/hal/infineon/abstraction-rtos/LICENSE"),
        ("Infineon WHD expansion", "modules/hal/infineon/whd-expansion/LICENSE.txt"),
        (
            "CYW43439 resources\n"
            "Copyright (c) 2019, Cypress Semiconductor Corporation, All Rights Reserved",
            "modules/hal/infineon/whd-expansion/WHD/COMPONENT_WIFI5/resources/LICENSE-permissive-binary-license-1.0.txt",
        ),
        (
            "CYW43439 firmware and regulatory data as listed by the Zephyr HAL",
            "modules/hal/infineon/zephyr/blobs/license.txt",
        ),
    ]:
        texts.extend([label, (ws / file).read_text(encoding="utf-8", errors="replace")])
    (folder / FILES[2]).write_text("\n\n".join(texts), encoding="utf-8")
    verify(folder, os.environ["GITHUB_SHA"])


ESP_BOARD = "esp32s3_devkitc/esp32s3/procpu"
ESP_LIMIT = 0x3B0000
ESP_NAME = f"tznprobe-firmware-v{VERSION}-esp32s3-n16r8"


def describe_esp(data, variant, commit, revision):
    """Check the S3 ROM header, storage boundary and embedded identity."""
    marker = f"TZNPROBE-ESP/1|{ESP_BOARD}|{variant}|{VERSION}|{revision}|2|END\0".encode()
    if (
        not 24 < len(data) <= ESP_LIMIT
        or data[0] != 0xE9
        or data[12:14] != b"\x09\x00"
        or data[3] >> 4 != 4
    ):
        raise ValueError("Expected a 16 MiB ESP32-S3 image below the storage partition")
    if data.count(marker) != 1 or data.count(b"TZNPROBE-ESP/") != 1:
        raise ValueError("Firmware identity does not match the build")
    return dict(
        schema=1,
        board=ESP_BOARD,
        family=9,
        version=VERSION,
        variant=variant,
        revision=revision,
        commit=commit,
        size=len(data),
        start=0,
        end_exclusive=len(data),
        pairing_layout=2,
        sha256=hashlib.sha256(data).hexdigest(),
        hosts=">=4.0.0, <5.0.0",
    )


ESP_FILES = [ESP_NAME + ".bin", ESP_NAME + ".json"]


def verify_esp(folder, commit):
    if not re.fullmatch("[0-9a-f]{40}", commit):
        raise ValueError("Unexpected ESP firmware commit")
    data = (folder / ESP_FILES[0]).read_bytes()
    meta = describe_esp(data, "normal", commit, commit[:12])
    if json.loads((folder / ESP_FILES[1]).read_text()) != meta:
        raise ValueError("Wrong ESP firmware metadata or checksum")
    return meta


def usb_ids(path):
    config = path.read_text()
    result = []
    for key in ("VID", "PID"):
        values = re.findall(rf"^CONFIG_PROBE_{key}=(0x[0-9a-fA-F]+)$", config, re.M)
        if len(values) != 1 or not 0 < int(values[0], 16) <= 65535:
            raise ValueError("Missing or ambiguous USB identity")
        result.append(int(values[0], 16))
    return tuple(result)


def esp_identity(publish=False):
    actual = usb_ids(Path("app/boards/esp32s3_devkitc_esp32s3_procpu.conf"))
    # https://pid.codes/1209/ reserves common functions and InterBiometrics IDs.
    if publish and actual[0] == 0x1209 and actual[1] < 0x2000:
        if not (
            actual == (0x1209, 1)
            and VERSION == "3.0.0"
            and os.getenv("GITHUB_EVENT_NAME") == "push"
            and os.getenv("GITHUB_REF") == "refs/tags/v4.0.0"
            and os.getenv("TZNPROBE_PRIVATE_EVALUATION") == "v4.0.0"
        ):
            raise ValueError("Private USB test or reserved identity cannot be published")
    return actual


def check_esp_identity(build, publish=False):
    """Check what Kconfig and devicetree actually selected for the ROM image."""
    if usb_ids(build / ".config") != esp_identity(publish):
        raise ValueError("Host and ESP firmware USB identities differ")
    dts = (build / "zephyr.dts").read_text()
    storage = re.search(
        r"storage_partition:\s*partition@[a-f0-9]+\s*\{[^}]*?reg\s*=\s*<\s*(0x[0-9a-f]+)", dts
    )
    if not storage or int(storage[1], 16) != ESP_LIMIT:
        raise ValueError("Unexpected ESP storage partition offset")
