"""Project commands. Bootstrap uses only the standard library."""

import argparse
import hashlib
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".probe"
WS = CACHE / "ws"
BIN = CACHE / "runtime/bin"
PYTHON = "3.15.3"
SDK = CACHE / "zephyr-sdk-1.0.1"
OUT = ROOT / "out"
BOARD = "rpi_pico/rp2040/w"
ARCHIVES = {
    "zephyr-sdk-1.0.1_linux-x86_64_minimal.tar.xz": "ca9bc0ff66fafca1dac9d592a36d953c"
    "f16d096a9d09b1c0357f021cf9f6a7eb",
    "toolchain_gnu_linux-x86_64_arm-zephyr-eabi.tar.xz": "21b85981cb5a1818d9bc53d82af80f20"
    "8946ec038b982ff1907287572ed3a634",
}


def run(*args, cwd=ROOT):
    subprocess.run(args, cwd=cwd, check=True)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def doctor():
    free = shutil.disk_usage(ROOT).free / 2**30
    print(
        f"{platform.system()} {platform.machine()}, Python {platform.python_version()}, "
        f"{free:.1f} GiB free",
        flush=True,
    )
    if free < 10:
        print("Warning: less than 10 GiB free", file=sys.stderr)
    if (
        sys.version_info[:2] < (3, 12)
        or platform.system() != "Linux"
        or platform.machine() != "x86_64"
    ):
        raise SystemExit("Use Linux x86_64 and Python 3.12+ (tested on Ubuntu 24.04).")
    missing = [
        tool
        for tool in ("git", "curl", "tar", "xz", "make", "gcc", "g++")
        if not shutil.which(tool)
    ]
    if missing:
        raise SystemExit("Missing tools: " + ", ".join(missing))
    for path in (
        BIN / "west",
        WS / "zephyr/VERSION",
        SDK / "gnu/arm-zephyr-eabi/bin/arm-zephyr-eabi-gcc",
    ):
        print("ok" if path.exists() else "setup needed", path.relative_to(ROOT))


ESP_TOOLCHAIN = "toolchain_gnu_linux-x86_64_xtensa-espressif_esp32s3_zephyr-elf.tar.xz"
ESP_HASH = "904d42b75e4d819c58b0db640783911e508b9ee2a627eb5daffb907465a34be1"
ESP_BIN = CACHE / "esp/bin"


def sdk_archive(name, expected):
    path = CACHE / name
    if not path.exists() or digest(path) != expected:
        run(
            "curl",
            "-fsSL",
            "--retry",
            "3",
            "-o",
            path,
            f"https://github.com/zephyrproject-rtos/sdk-ng/releases/download/v1.0.1/{name}",
        )
    if digest(path) != expected:
        raise SystemExit(f"Checksum mismatch: {name}")
    dest = CACHE if name.startswith("zephyr") else SDK / "gnu"
    dest.mkdir(exist_ok=True)
    run("tar", "-xf", path, "-C", dest)


def setup(esp=False):
    import assets

    doctor()
    uv = CACHE / "bootstrap/bin/uv"
    if not uv.exists():
        run(sys.executable, "-m", "venv", CACHE / "bootstrap")
    # Use the same distribution hashes for bootstrap and the managed environment.
    pins = Path("requirements.lock").read_text().replace("\\\n", " ").splitlines()
    bootstrap = CACHE / "bootstrap/uv.txt"
    bootstrap.write_text(next(line for line in pins if line.startswith("uv==")) + "\n")
    run(uv.parent / "python", "-m", "pip", "install", "--require-hashes", "-r", bootstrap)
    if not (BIN / "python").exists():
        run(uv, "python", "install", "--no-bin", PYTHON)
        run(uv, "venv", "--python", PYTHON, BIN.parent)
    run(uv, "pip", "sync", "--require-hashes", "--python", BIN / "python", "requirements.lock")
    assets.setup(CACHE / "terminal")
    # A nested workspace prevents west from modifying a parent checkout.
    (WS / ".west").mkdir(parents=True, exist_ok=True)
    (WS / "manifest").mkdir(exist_ok=True)
    (WS / ".west/config").write_text("[manifest]\npath = manifest\n")
    manifest = Path("west.yml").read_text()
    esp = esp or (SDK / ".esp-installed").exists()
    if esp:
        import yaml

        spec = yaml.safe_load(manifest)
        projects = spec["manifest"]["projects"]
        zephyr = next(item for item in projects if item["name"] == "zephyr")
        allow = zephyr["import"]["name-allowlist"]
        allow.extend(name for name in ("hal_espressif", "hal_xtensa") if name not in allow)
        manifest = yaml.safe_dump(spec, sort_keys=False)
    (WS / "manifest/west.yml").write_text(manifest)
    run("west", "update", "--narrow", "-o=--depth=1", cwd=WS)
    # The Pico W uses the CYW43439 firmware and Murata 1YN regulatory data.
    run(
        "west",
        "blobs",
        "fetch",
        "hal_infineon",
        "--allow-regex",
        r"img/whd/resources/(firmware/COMPONENT_43439/43439A0\.bin|"
        r"clm/COMPONENT_43439/COMPONENT_MURATA-1YN/43439A0\.clm_blob)$",
        cwd=WS,
    )
    if (
        not (SDK / ".installed").exists()
        or not (SDK / "gnu/arm-zephyr-eabi/bin/arm-zephyr-eabi-gcc").exists()
    ):
        for name, expected in ARCHIVES.items():
            sdk_archive(name, expected)
        run("./setup.sh", "-h", cwd=SDK)
        (SDK / ".installed").touch()
    if esp:
        marker = SDK / ".esp-installed"
        target = "xtensa-espressif_esp32s3_zephyr-elf"
        if not (
            marker.exists()
            and marker.read_text() == ESP_HASH
            and (SDK / "gnu" / target / "bin" / f"{target}-gcc").is_file()
        ):
            marker.unlink(missing_ok=True)
            sdk_archive(ESP_TOOLCHAIN, ESP_HASH)
            marker.write_text(ESP_HASH)
        if not (ESP_BIN / "python").exists():
            run(uv, "venv", "--python", "3.12", ESP_BIN.parent)
        run(uv, "pip", "sync", "--require-hashes", "--python", ESP_BIN / "python", "dev/esp.lock")
        # Zephyr 4.5.1 verifies the entire module when Wi-Fi is enabled.
        run("west", "blobs", "fetch", "hal_espressif", cwd=WS)
    doctor()


def build(guarded=False, esp=False):
    import json

    from firmware import ESP_BOARD, check_esp_identity, describe, describe_esp

    board = ESP_BOARD if esp else BOARD
    # Cached west builds can retain a pre-port CONF_FILE containing only prj.conf.
    config = ROOT / "app/boards" / (board.replace("/", "_") + ".conf")
    variant = "guarded" if guarded else "normal"
    dest = OUT / (f"s3-{variant}" if esp else variant)
    image = dest / ("zephyr/zephyr.bin" if esp else "zephyr/zephyr.uf2")
    checksum = image.with_suffix(image.suffix + ".sha256")
    checksum.unlink(missing_ok=True)
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    revision = commit[:12]
    if subprocess.check_output(
        ["git", "status", "--porcelain", "--untracked-files=normal", "--", "app", "dev", "west.yml"]
    ):
        revision += "-dirty"
    run(
        "west",
        "build",
        "-b",
        board,
        "-d",
        dest,
        ROOT / "app",
        "--",
        f"-DCONF_FILE={ROOT / 'app/prj.conf'};{config}",
        f"-DPROBE_REVISION={revision}",
        f"-DAPP_BUILD_VERSION={revision}",
        f"-DCONFIG_PROBE_GUARDED={'y' if guarded else 'n'}",
        "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
        f"-DWEST_TOPDIR={WS}",
        cwd=WS,
    )
    if esp:
        check_esp_identity(image.parent)
    meta = (describe_esp if esp else describe)(image.read_bytes(), variant, commit, revision)
    image.with_suffix(".json").write_text(json.dumps(meta, indent=2) + "\n")
    (dest / "revision").write_text(revision + "\n")
    checksum.write_text(f"{digest(image)}  {image.name}\n")
    print(image)


def test():
    run("python", "-m", "pytest", "-q", "tests")
    run(
        "west",
        "twister",
        "-j",
        "2",
        "-T",
        ROOT / "app/tests",
        "-p",
        "native_sim/native/64",
        "--inline-logs",
        "--outdir",
        OUT / "twister",
        "--clobber-output",
        cwd=WS,
    )


def check():
    run("shellcheck", "probe")
    run("ruff", "check", "dev", "tests")
    run("ruff", "format", "--check", "dev", "tests")
    run(
        "clang-format",
        "--dry-run",
        "--Werror",
        f"--style=file:{WS}/zephyr/.clang-format",
        *sorted(p for p in Path("app").rglob("*") if p.suffix in (".c", ".h")),
    )
    test()
    build()
    build(True)


def main():
    parser = argparse.ArgumentParser(prog="./probe", description=__doc__)
    commands = parser.add_subparsers(dest="cmd", required=True)
    for name, help_text in {
        "devices": "List RP2040 bootloaders and probes without opening ports",
        "doctor": "Inspect prerequisites and disk space",
        "setup": "Install project-local dependencies",
        "lock": "Refresh Python versions after setup",
        "clean": "Remove generated out/ only",
        "test": "Run host and Zephyr native tests",
        "check": "Lint, test and build both images",
        "build": "Build Pico W UF2 or ESP32-S3 BIN",
        "flash": "Install a checked UF2 on a mounted RP2040",
        "bootsel": "Return a running probe to ROM",
        "test-hardware": "Exercise the running probe (transmits UART data)",
    }.items():
        sub = commands.add_parser(name, help=help_text)
        if name in ("setup", "build"):
            sub.add_argument("--esp", action="store_true", help="Enable ESP32-S3 support")
        if name in ("build", "flash"):
            sub.add_argument(
                "--guarded",
                action="store_true",
                help="Return to ROM after 60 s (Pico) or 90 s (S3)",
            )
        if name in ("flash", "bootsel", "test-hardware"):
            sub.add_argument("--port", required=True, help="Physical USB path, e.g. 3-3.4.1")
        if name == "test-hardware":
            sub.add_argument(
                "--wired", action="store_true", help="Both TX/RX jumpers are installed"
            )
    if (BIN / "west").exists():
        import wireless

        wireless.arguments(commands)
    import s3_lab

    lab = commands.add_parser(
        "s3-lab", help="Build an isolated S3 USB experiment or test an installed one"
    )
    lab.add_argument("variant", choices=s3_lab.BUILDS)
    lab.add_argument(
        "--port", help="Test an unwired lab device on this physical USB path instead of building"
    )
    lab.add_argument("--raw-usb", action="store_true", help="Also test vendor control requests")
    args = parser.parse_args()
    os.environ.update(
        PATH=f"{BIN}:{ESP_BIN}:{os.environ['PATH']}",
        VIRTUAL_ENV=str(BIN.parent),
        ZEPHYR_BASE=str(WS / "zephyr"),
        ZEPHYR_SDK_INSTALL_DIR=str(SDK),
        ZEPHYR_TOOLCHAIN_VARIANT="zephyr",
        CCACHE_DIR=str(CACHE / "ccache"),
        UV_CACHE_DIR=str(CACHE / "uv-cache"),
        UV_PYTHON_INSTALL_DIR=str(CACHE / "python"),
    )
    if args.cmd == "doctor":
        doctor()
    elif args.cmd == "setup":
        setup(args.esp)
    elif args.cmd == "clean":
        if OUT.exists():
            shutil.rmtree(OUT)
    elif not (BIN / "west").exists():
        parser.error("Run ./probe setup first")
    elif args.cmd in ("pair", "tunnel", "terminal", "test-wireless"):
        wireless.dispatch(args)
    elif args.cmd == "s3-lab":
        if not (ESP_BIN / "esptool").exists():
            parser.error("Run ./probe setup --esp first")
        if args.port:
            run(
                ESP_BIN / "python",
                ROOT / "dev/s3_lab.py",
                args.variant,
                args.port,
                str(int(args.raw_usb)),
            )
        else:
            s3_lab.build(run, ROOT, WS, args.variant)
    elif args.cmd == "lock":
        run(
            "uv",
            "pip",
            "compile",
            "--upgrade",
            "--generate-hashes",
            "--no-annotate",
            "--no-header",
            "requirements.in",
            "-o",
            "requirements.lock",
        )
    elif args.cmd == "build":
        build(args.guarded, args.esp)
    elif args.cmd == "test":
        test()
    elif args.cmd == "check":
        check()
    else:
        from hardware import dispatch

        dispatch(args, OUT)


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.CalledProcessError) as exc:
        sys.exit(f"probe: {exc}")
