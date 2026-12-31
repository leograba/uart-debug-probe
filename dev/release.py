"""Host and firmware release assembly. No upload, repository writes, USB or credentials."""

import argparse
import hashlib
import html
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

import firmware

PLATFORMS = ("linux-x86_64", "linux-arm64", "windows-x86_64", "macos-arm64")
TOOLS = ("tznprobe", "tznprobe-gui")
PLATFORM_NAMES = {
    "linux-x86_64": "Linux x86-64",
    "linux-arm64": "Linux ARM64",
    "windows-x86_64": "Windows x86-64",
    "macos-arm64": "macOS Apple silicon",
}
# Archives of releases up to 3.7.0 that the guide does not offer.
UNLISTED = ("macos-x86_64",)
DIST = Path("dist")
VERSION = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]


def validate(tag, released=False):
    """released: an existing stable release, which may be older than the workspace."""
    if released:
        if not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
            raise ValueError("Expected the tag of a stable release, v<major>.<minor>.<patch>")
        return True
    match = re.fullmatch(r"v(\d+\.\d+\.\d+)(?:-(alpha|beta|rc)\.[1-9]\d*)?", tag)
    if not match or match[1] != VERSION:
        raise ValueError(
            "Expected v<workspace-version> optionally followed by -alpha.N, -beta.N or -rc.N"
        )
    return match[2] is None


def filename(tag, tool, platform):
    ext = "tar.gz" if platform.startswith("linux") else "zip"
    return f"{tool}-{tag}-{platform}.{ext}"


def font_notices():
    """The desktop app embeds these fonts, which cargo metadata cannot see."""
    fonts = Path(__file__).resolve().parent.parent / "crates/tznprobe-gui/fonts"
    licenses = {f.name.split("-")[0] for f in fonts.glob("*-LICENSE.txt")}
    families = {f.name.split("-")[0] for f in fonts.glob("*.ttf")}
    if not families or families != licenses:
        raise ValueError("every embedded font family needs its license file")
    return [
        f"{name} fonts, embedded in tznprobe-gui\n\n"
        + (fonts / f"{name}-LICENSE.txt").read_text(encoding="utf-8")
        for name in sorted(families)
    ]


def notices(target):
    command = [
        "cargo",
        "metadata",
        "--format-version",
        "1",
        "--locked",
        "--filter-platform",
        target,
    ]
    packages = json.loads(subprocess.check_output(command))["packages"]
    result = ["tznprobe third-party components in this platform build and toolchain"]
    seen = set()
    for pkg in sorted(packages, key=lambda p: p["id"]):
        if not pkg["source"]:
            continue
        root = Path(pkg["manifest_path"]).parent
        result.append(
            f"{pkg['name']} {pkg['version']}  {pkg['license']}  {pkg['repository'] or ''}"
        )
        files = (
            list(root.glob("LICENSE*")) + list(root.glob("COPYING*")) + list(root.glob("NOTICE*"))
        )
        if pkg["license_file"]:
            files.append(root / pkg["license_file"])
        if pkg["name"] == "openssl-src":
            files.append(root / "openssl/LICENSE.txt")
        for f in sorted(files):
            if f.is_file():
                content = f.read_text(errors="replace")
                if content not in seen:
                    result.append(content)
                    seen.add(content)
    return "\n\n".join(result + font_notices())


def package(tag, platform):
    host = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].split()[0]
    arch = "aarch64" if platform.endswith("arm64") else "x86_64"
    os_name = {"linux": "linux", "macos": "darwin", "windows": "windows"}[platform.split("-")[0]]
    if not host.startswith(arch + "-") or os_name not in host:
        raise ValueError("runner and package target disagree")
    text = notices(host)
    DIST.mkdir(exist_ok=True)
    for tool in TOOLS:
        exe = tool + (".exe" if platform.startswith("windows") else "")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            dst = root
            if platform.startswith("macos") and tool.endswith("-gui"):
                app = root / "tznprobe.app" / "Contents"
                dst = app / "MacOS"
                dst.mkdir(parents=True)
                # Keep the notices when the user copies just the app to Applications.
                (app / "Resources").mkdir()
                (app / "Resources/THIRD-PARTY.txt").write_text(text, encoding="utf-8")
                (app / "Info.plist").write_bytes(
                    plistlib.dumps(
                        dict(
                            CFBundleIdentifier="io.github.leograba.tznprobe",
                            CFBundleName="tznprobe",
                            CFBundleExecutable=exe,
                            CFBundlePackageType="APPL",
                            CFBundleVersion=VERSION,
                            CFBundleShortVersionString=VERSION,
                            NSHighResolutionCapable=True,
                        )
                    )
                )
            shutil.copy2(Path("target/release") / exe, dst / exe)
            if platform.startswith("macos"):
                identity = os.environ.get("TZNPROBE_SIGN_IDENTITY") or "-"
                bundle = root / "tznprobe.app" if tool.endswith("-gui") else dst / exe
                flags = [] if identity == "-" else ["--timestamp", "--options", "runtime"]
                subprocess.run(
                    ["codesign", "--force", "--sign", identity, *flags, bundle], check=True
                )
                subprocess.run(["codesign", "--verify", "--strict", bundle], check=True)
            if platform.startswith("windows") and os.environ.get("TZNPROBE_CERT_SHA1"):
                subprocess.run(
                    [
                        "signtool",
                        "sign",
                        "/sha1",
                        os.environ["TZNPROBE_CERT_SHA1"],
                        "/fd",
                        "sha256",
                        dst / exe,
                    ],
                    check=True,
                )
                subprocess.run(["signtool", "verify", "/pa", dst / exe], check=True)
            if platform.startswith("linux") and tool == "tznprobe":
                shutil.copy2("scripts/tznprobe-dev-links", root)
            (root / "THIRD-PARTY.txt").write_text(text, encoding="utf-8")
            name = DIST / filename(tag, tool, platform)
            if name.suffix == ".gz":
                with tarfile.open(name, "w:gz") as archive:
                    for file in sorted(root.iterdir()):
                        archive.add(file, arcname=file.name)
            else:
                with zipfile.ZipFile(name, "w", zipfile.ZIP_DEFLATED) as archive:
                    for file in sorted(root.rglob("*")):
                        if file.is_file():
                            archive.write(file, file.relative_to(root))
            if platform.startswith("macos") and os.environ.get("TZNPROBE_NOTARY_PROFILE"):
                subprocess.run(
                    [
                        "xcrun",
                        "notarytool",
                        "submit",
                        name,
                        "--wait",
                        "--keychain-profile",
                        os.environ["TZNPROBE_NOTARY_PROFILE"],
                    ],
                    check=True,
                )
            print(name, name.stat().st_size)


# Firmware that host-only releases carry unchanged, by the tag that built it:
# the source commit and the SHA-256 of each of its three files.
BUNDLES = {
    "v3.1.0": (
        "7c2ed2ababb3a1197c1f968fab7a54bf5c49e30c",
        {
            "tznprobe-firmware-v2.1.0-pico-w.uf2": "dcc23a57bf7684345dc79faacc461a09a3561f752236e172614161584e9d7655",  # noqa: E501
            "tznprobe-firmware-v2.1.0-pico-w.json": "564061435cc0b16834440af738219f0964267231f745d2633ac5d3a0526747cd",  # noqa: E501
            "FIRMWARE-NOTICES.txt": "960d057f5b1a0bc1143aa95cd32d0af912f231657653640df6f7ef545e2faa8f",  # noqa: E501
        },
    ),
    "v3.6.0": (
        "b6fe279763c3facd370890c3d91cde9f71d4bae5",
        {
            "tznprobe-firmware-v2.2.0-pico-w.uf2": "9172d6a222d7f40cdf70447a74f7e898a005b42b294bcebe51a6c52c40b8f369",  # noqa: E501
            "tznprobe-firmware-v2.2.0-pico-w.json": "ec539c2cd77144bc03cf835ef3f47d9ea83b9045af5f01b655c312ff4554d274",  # noqa: E501
            "FIRMWARE-NOTICES.txt": "960d057f5b1a0bc1143aa95cd32d0af912f231657653640df6f7ef545e2faa8f",  # noqa: E501
        },
    ),
    "v3.8.0": (
        "5f74987e15d19406c0ea123e91c69c2041803fb7",
        {
            "tznprobe-firmware-v2.3.0-pico-w.uf2": "359e738f83b03b89507c8c183dcb9cf3d0231ce2654e5552bbadce9813c31572",  # noqa: E501
            "tznprobe-firmware-v2.3.0-pico-w.json": "8d37a40b35b2fa32ea1e5994367fd31142d13f1595db61795f87a71948e4d32e",  # noqa: E501
            "FIRMWARE-NOTICES.txt": "960d057f5b1a0bc1143aa95cd32d0af912f231657653640df6f7ef545e2faa8f",  # noqa: E501
        },
    ),
}
# The latest release that built firmware. A release whose firmware inputs
# are unchanged since that commit republishes its three files: a rebuild
# would give the same version another revision. After a firmware release,
# add its entry above and name it here.
CARRIED = "v3.8.0"
INPUTS = ("app", "west.yml", "requirements.lock", "dev/firmware.py")


def source_tag():
    """The tag whose firmware this release carries, or None to build it here.

    The workflow decides once, in a full checkout, and passes the answer to
    its other jobs as FIRMWARE_SOURCE."""
    known = os.environ.get("FIRMWARE_SOURCE")
    if known is not None:
        if known not in ("", CARRIED):
            raise ValueError("unknown firmware source")
        return known or None
    source, pins = BUNDLES[CARRIED]
    diff = subprocess.run(["git", "diff", "--quiet", source, "HEAD", "--", *INPUTS])
    if diff.returncode == 0:
        return CARRIED
    if diff.returncode != 1:
        raise ValueError("cannot compare firmware inputs: a full checkout is required")
    if f"{firmware.NAME}.uf2" in pins:
        raise ValueError("Firmware inputs changed: bump the firmware version before releasing")
    return None


def carried_files():
    pins = BUNDLES[CARRIED][1]
    return firmware.FILES + (firmware.ESP_FILES if any(k.endswith(".bin") for k in pins) else [])


def pinned():
    source, pins = BUNDLES[CARRIED]
    if sorted(pins) != sorted(carried_files()):
        raise ValueError("Carried firmware does not match this firmware version")
    for name in carried_files():
        if hashlib.sha256((DIST / name).read_bytes()).hexdigest() != pins.get(name):
            raise ValueError("Pinned release asset mismatch")
    return firmware.verify(DIST, source)


def manifest(tag):
    files = [filename(tag, t, p) for t in TOOLS for p in PLATFORMS] + firmware.FILES
    if not source_tag() or len(carried_files()) > len(firmware.FILES):
        files += firmware.ESP_FILES
    if sorted(p.name for p in DIST.iterdir()) != sorted(files):
        raise ValueError("incomplete release or unexpected files")
    data = {
        "tag": tag,
        "commit": os.environ["GITHUB_SHA"],
        "assets": files,
    }
    if source_tag():
        # Null keeps apps that do not know this bundle looking at older releases.
        data["firmware"] = None
        data["bundled_firmware"] = pinned()
        data["firmware_source_tag"] = CARRIED
        if firmware.ESP_FILES[0] in files:
            data["esp_firmware"] = firmware.verify_esp(DIST, BUNDLES[CARRIED][0])
    else:
        data["firmware"] = firmware.verify(DIST, os.environ["GITHUB_SHA"])
        data["esp_firmware"] = firmware.verify_esp(DIST, os.environ["GITHUB_SHA"])
    (DIST / "release.json").write_text(json.dumps(data, indent=2) + "\n")
    sums = []
    for name in files + ["release.json"]:
        f = DIST / name
        if f.is_symlink() or not f.is_file() or not f.stat().st_size:
            raise ValueError("invalid release artifact")
        sums.append(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {name}\n")
    (DIST / "SHA256SUMS").write_text("".join(sums), newline="\n")


def guide(tag, site, repo, strict=True, released=False):
    """released: build main's guide around an existing release. Its downloads
    come from its own manifest, since main may have added or renamed archives."""
    data = json.loads((DIST / "release.json").read_text())
    name = re.compile(
        rf"(tznprobe-gui|tznprobe)-{re.escape(tag)}-([a-z0-9_]+-[a-z0-9_]+)\.(?:tar\.gz|zip)"
    )
    meta = data.get("firmware")
    source = data.get("commit")
    pins = {}
    if "bundled_firmware" in data:
        origin = data.get("firmware_source_tag")
        if meta is not None or not isinstance(origin, str) or origin not in BUNDLES:
            raise ValueError("ambiguous firmware source")
        source, pins = BUNDLES[origin]
        meta = data["bundled_firmware"]
        if (
            not isinstance(meta, dict)
            or meta.get("sha256") not in [v for k, v in pins.items() if k.endswith(".uf2")]
            or (not released and (origin != CARRIED or meta != pinned()))
        ):
            raise ValueError("invalid pinned firmware")
    extras = []
    if isinstance(meta, dict):
        version = meta.get("version")
        if (
            not isinstance(version, str)
            or not re.fullmatch(r"\d+\.\d+\.\d+", version)
            or meta.get("board") != firmware.BOARD
            or meta.get("variant") != "normal"
            or not meta.get("commit")
            or meta["commit"] != source
        ):
            raise ValueError("unsupported firmware manifest")
        base = f"tznprobe-firmware-v{version}-pico-w"
        extras = [base + ".uf2", base + ".json", "FIRMWARE-NOTICES.txt"]
        if any(data["assets"].count(a) != 1 for a in extras):
            raise ValueError("missing firmware downloads")
        if released:
            digest = hashlib.sha256((DIST / extras[0]).read_bytes()).hexdigest()
            if digest != meta.get("sha256") or json.loads((DIST / extras[1]).read_text()) != meta:
                raise ValueError("firmware digest or sidecar mismatch")
            if "bundled_firmware" in data and any(
                hashlib.sha256((DIST / name).read_bytes()).hexdigest() != pins.get(name)
                for name in extras
            ):
                raise ValueError("carried firmware file mismatch")
        if not released and meta != firmware.verify(DIST, source):
            raise ValueError("firmware metadata mismatch")
    elif not released:
        raise ValueError("missing firmware manifest")
    esp = data.get("esp_firmware")
    if esp is not None:
        if (
            not isinstance(meta, dict)
            or not isinstance(esp, dict)
            or esp.get("board") != firmware.ESP_BOARD
            or esp.get("version") != version
            or esp.get("variant") != "normal"
            or esp.get("commit") != source
        ):
            raise ValueError("invalid ESP firmware manifest")
        base = f"tznprobe-firmware-v{version}-esp32s3-n16r8"
        binary, side = base + ".bin", base + ".json"
        if (
            any(data["assets"].count(a) != 1 for a in (binary, side))
            or hashlib.sha256((DIST / binary).read_bytes()).hexdigest() != esp.get("sha256")
            or json.loads((DIST / side).read_text()) != esp
        ):
            raise ValueError("ESP firmware digest or sidecar mismatch")
        if not released and esp != firmware.verify_esp(DIST, source):
            raise ValueError("ESP firmware metadata mismatch")
        extras.extend([binary, side])
    archives = [a for a in data["assets"] if a not in extras]
    found = [name.fullmatch(asset) for asset in archives]
    expected = sorted(filename(tag, t, p) for t in TOOLS for p in PLATFORMS)
    if data["tag"] != tag or not all(found) or len(set(archives)) != len(found):
        raise ValueError("mismatched download manifest")
    if not released and sorted(archives) != expected:
        raise ValueError("mismatched download manifest")
    assets = {(m[1], m[2]): m[0] for m in found if m[2] not in UNLISTED}
    platforms = [p for p in PLATFORMS if any(k[1] == p for k in assets)]
    platforms += sorted({k[1] for k in assets} - set(PLATFORMS))
    if not any(k[0] == "tznprobe-gui" for k in assets):
        raise ValueError("no desktop app in the download manifest")
    root = Path("user-docs")
    cover = (root / "index.html").read_text()
    text = " ".join(p.read_text() for p in root.glob("*.html")).casefold()
    if strict:
        if "labgrid" not in cover.casefold() or "tznprobe" not in cover.casefold():
            raise ValueError(
                "documentation handoff pending: feature labgrid and tznprobe on the cover"
            )
        for word in [
            "pyserial",
            "miniterm",
            "gensio",
            "windows",
            "macos",
            "linux",
            "tznprobe attach",
        ]:
            if word not in text:
                raise ValueError(f"missing guide content for {word}")
    site.mkdir(exist_ok=False)
    shutil.copytree(root / "assets", site / "assets")
    url = f"https://github.com/{repo}/releases/download/{tag}"

    def link(tool, platform):
        # site.js reads these attributes to aim the cover's download button.
        if (tool, platform) not in assets:
            return "<td>Not available</td>"
        name = html.escape(assets[tool, platform])
        return (
            f'<td><a href="{url}/{name}" data-tool="{tool}" '
            f'data-platform="{platform}">{name}</a></td>'
        )

    rows = "".join(
        f"<tr><td>{PLATFORM_NAMES.get(p, p)}</td>"
        f"{link('tznprobe-gui', p)}{link('tznprobe', p)}</tr>"
        for p in platforms
    )
    heading = (
        f'<h3 id="firmware-download">Pico W firmware {version} · RP2040</h3>' if extras else ""
    )
    if esp is not None and version in ("3.0.0", "3.1.0"):
        heading = (
            '<h3 id="firmware-download">Firmware downloads</h3>'
            f"<p><strong>{html.escape(firmware.EVALUATION)}</strong></p>"
            f'<h3 id="firmware-pico">Pico W firmware {version} · RP2040</h3>'
        )
    fw_links = (
        f"{heading}"
        "<p>Either app downloads and installs this for you. The files are here for "
        '<a href="get-started.html#offline">offline use</a>: '
        f'<a href="{url}/{extras[0]}">{extras[0]}</a> · '
        f'<a href="{url}/{extras[1]}">metadata</a> · '
        f'<a href="{url}/{extras[2]}">notices</a> · '
        '<a href="get-started.html#flash">installation steps</a></p>'
        if extras
        else "<p>Firmware downloads and the Firmware panel start with tznprobe 3.1. "
        'For this release <a href="get-started.html#build">build from source</a>.</p>'
    )
    if esp is not None:
        fw_links += (
            f'<h3 id="firmware-s3">ESP32-S3 N16R8 firmware {version}</h3>'
            f'<p>Use the native USB connector. <a href="{url}/{binary}">{binary}</a> · '
            f'<a href="{url}/{side}">metadata</a> · <a href="{url}/{extras[2]}">notices</a></p>'
        )
    downloads = (
        f'<section class="content" id="release-downloads"><h2 id="downloads">Downloads · {tag}</h2>'
        '<div class="table"><table><thead><tr><th>Platform</th><th>Desktop app</th>'
        f"<th>Command line</th></tr></thead><tbody>{rows}</tbody></table></div>"
        f"{fw_links}"
        f'<p>Check a download against <a href="{url}/SHA256SUMS">SHA256SUMS</a> '
        f'and <a href="{url}/release.json">release.json</a>, as described in '
        '<a href="install.html#verify">verify what you downloaded</a>.</p></section>'
    )
    cover_slots = {
        "<!-- release-download -->": '<a class="button primary" id="download" '
        'href="#release-downloads">Download tznprobe</a>',
        "<!-- release-download-note -->": f'<p class="download-note"><span id="download-build">'
        f'</span>{tag} · <a href="#release-downloads">All downloads</a> · '
        '<a href="install.html">Install steps</a></p>',
        "</article>": downloads + "</article>",
    }
    for page in root.glob("*.html"):
        body = page.read_text()
        if page.name in ("install.html", "serial-apps.html"):
            body = body.replace("-VERSION-", f"-{tag}-").replace(
                "<code>VERSION</code>", f"<code>{tag}</code>"
            )
        if '<p class="meta">' not in body:
            raise ValueError(f"missing version slot: {page}")
        body = body.replace(
            '<p class="meta">',
            f'<p class="meta"><a href="index.html#release-downloads">tznprobe '
            f"{tag} downloads</a><br>",
        )
        if page.name == "index.html":
            for slot, content in cover_slots.items():
                if body.count(slot) != 1:
                    raise ValueError(f"missing cover slot: {slot}")
                body = body.replace(slot, content)
        (site / page.name).write_text(body)
    # The plain index for agents. The site checks below compare it with the pages.
    shutil.copy2(root / "llms.txt", site / "llms.txt")
    sys.path.insert(0, str(Path("tests").resolve()))
    import test_user_docs as docs

    docs.SITE = site.resolve()
    docs.PAGES = sorted(docs.SITE.glob("*.html"))
    checks = [value for name, value in vars(docs).items() if name.startswith("test_")]
    if not checks:
        raise ValueError("no site checks found")
    for check in checks:
        check()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action",
        choices=[
            "validate",
            "package",
            "source",
            "firmware",
            "manifest",
            "guide",
            "preview",
            "publish",
        ],
    )
    parser.add_argument("tag")
    parser.add_argument("--platform", choices=PLATFORMS)
    args = parser.parse_args()
    # publish: the guide on main with the downloads of the latest stable release.
    validate(args.tag, released=args.action == "publish")
    if args.action == "package":
        package(args.tag, args.platform)
    elif args.action == "source":
        # Empty when the firmware is built at this commit.
        if tag := source_tag():
            print(tag, BUNDLES[tag][0], *carried_files())
    elif args.action == "firmware":
        if source_tag():
            pinned()
        else:
            firmware.package(DIST)
    elif args.action == "manifest":
        manifest(args.tag)
    elif args.action in ("guide", "preview", "publish"):
        guide(
            args.tag,
            Path("_site"),
            os.environ["GITHUB_REPOSITORY"],
            strict=args.action != "preview",
            released=args.action == "publish",
        )


if __name__ == "__main__":
    main()
