"""No network, tag creation or uploads. Use disposable asset fixtures."""

import hashlib
import json
import re
import shutil
import struct
from pathlib import Path

import firmware
import pytest
import release


@pytest.mark.parametrize("tag", ["latest", "v0.0.0", "v3.0.0x", "v3.0.0-rc.0", "v3.0.0+meta"])
def test_no_unqualified_release(tag):
    with pytest.raises(ValueError):
        release.validate(tag)


def test_release_tag():
    assert release.validate(f"v{release.VERSION}")
    assert not release.validate(f"v{release.VERSION}-rc.1")


def test_published_guide_takes_any_stable_release():
    # main may be ahead of the latest release, so the workspace version is not required.
    assert release.validate("v0.0.1", released=True)
    for tag in ("latest", "v0.0.1-rc.1", "0.0.1", "v0.0.1+meta"):
        with pytest.raises(ValueError):
            release.validate(tag, released=True)


def test_font_licenses_ship():
    fonts = Path("crates/tznprobe-gui/fonts")
    sources = (fonts / "README.md").read_text().splitlines()
    for font in fonts.glob("*.ttf"):
        row = next(line for line in sources if font.name in line)
        assert hashlib.sha256(font.read_bytes()).hexdigest() in row
    text = "\n".join(release.font_notices())
    for words in ("The Inter Project Authors", "The Roboto Mono Project Authors"):
        assert words in text
    assert text.count("SIL OPEN FONT LICENSE Version 1.1") == 2


def sample(folder):
    data = bytearray(512)
    struct.pack_into(
        "<8I", data, 0, 0x0A324655, 0x9E5D5157, 0x2000, firmware.BASE, 256, 0, 1, firmware.FAMILY
    )
    struct.pack_into("<I", data, 508, 0x0AB16F30)
    commit = "ab" * 20
    marker = (
        f"TZNPROBE-UF2/1|{firmware.BOARD}|normal|{firmware.VERSION}|{commit[:12]}|1|END".encode()
    )
    data[32 : 32 + len(marker)] = marker
    meta = firmware.describe(data, "normal", commit, commit[:12])
    (folder / firmware.FILES[0]).write_bytes(data)
    (folder / firmware.FILES[1]).write_text(json.dumps(meta))
    (folder / firmware.FILES[2]).write_text("test notices")
    return meta


def sample_esp(folder):
    data = bytearray(512)
    data[0], data[3], data[12] = 0xE9, 0x4F, 9
    commit = "ab" * 20
    marker = (
        f"TZNPROBE-ESP/1|{firmware.ESP_BOARD}|normal|{firmware.VERSION}|{commit[:12]}|2|END"
    ).encode()
    data[32 : 32 + len(marker)] = marker
    meta = firmware.describe_esp(data, "normal", commit, commit[:12])
    (folder / firmware.ESP_FILES[0]).write_bytes(data)
    (folder / firmware.ESP_FILES[1]).write_text(json.dumps(meta))
    return meta


def test_release_set(tmp_path, monkeypatch):
    monkeypatch.setattr(release, "DIST", tmp_path)
    monkeypatch.setenv("GITHUB_SHA", "ab" * 20)
    tag = f"v{release.VERSION}"
    for platform in release.PLATFORMS:
        for tool in release.TOOLS:
            (tmp_path / release.filename(tag, tool, platform)).write_bytes(b"test archive")
    forbidden = tmp_path / "firmware.uf2"
    forbidden.write_bytes(b"fixture")
    with pytest.raises(ValueError):
        release.manifest(tag)
    forbidden.unlink()
    with pytest.raises(ValueError):
        release.manifest(tag)
    meta = sample(tmp_path)
    with pytest.raises(ValueError):
        firmware.verify(tmp_path, "ff" * 20)
    # Host-only: the three files of the release that built the firmware.
    monkeypatch.setenv("FIRMWARE_SOURCE", release.CARRIED)
    pins = {n: hashlib.sha256((tmp_path / n).read_bytes()).hexdigest() for n in firmware.FILES}
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, ("ff" * 20, pins))
    with pytest.raises(ValueError, match="Unexpected firmware commit"):
        release.manifest(tag)
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, (meta["commit"], dict(pins, x="y")))
    with pytest.raises(ValueError, match="does not match"):
        release.manifest(tag)
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, (meta["commit"], pins))
    release.manifest(tag)
    data = json.loads((tmp_path / "release.json").read_text())
    assert len(data["assets"]) == 11 and data["firmware"] is None
    assert data["bundled_firmware"] == meta and data["firmware_source_tag"] == release.CARRIED
    for made in ("release.json", "SHA256SUMS"):
        (tmp_path / made).unlink()
    monkeypatch.setenv("FIRMWARE_SOURCE", "v0.0.0")
    with pytest.raises(ValueError, match="unknown firmware source"):
        release.manifest(tag)
    # Firmware built at the release commit.
    esp = sample_esp(tmp_path)
    monkeypatch.setenv("FIRMWARE_SOURCE", "")
    monkeypatch.setenv("GITHUB_SHA", "ff" * 20)
    with pytest.raises(ValueError, match="Unexpected firmware commit"):
        release.manifest(tag)
    monkeypatch.setenv("GITHUB_SHA", meta["commit"])
    release.manifest(tag)
    data = json.loads((tmp_path / "release.json").read_text())
    assert len(data["assets"]) == 13 and data["firmware"] == meta
    assert data["esp_firmware"] == esp
    for published in (False, True):
        site = tmp_path / f"dual-{published}"
        release.guide(tag, site, "test/repo", released=published)
        panel = (site / "index.html").read_text().split('id="firmware-download"', 1)[1]
        assert panel.index(firmware.EVALUATION) < panel.index(firmware.FILES[0])
        assert panel.index(firmware.EVALUATION) < panel.index(firmware.ESP_FILES[0])
    assert "bundled_firmware" not in data
    assert len((tmp_path / "SHA256SUMS").read_text().splitlines()) == 14
    image = tmp_path / firmware.FILES[0]
    image.write_bytes(image.read_bytes().replace(b"normal", b"danger"))
    with pytest.raises(ValueError):
        firmware.verify(tmp_path)
    with pytest.raises(ValueError, match="Pinned"):
        release.pinned()


def test_firmware_source_follows_the_inputs(monkeypatch):
    """Unchanged inputs carry the pinned files. Changed inputs need a new version."""
    monkeypatch.delenv("FIRMWARE_SOURCE", raising=False)
    calls = []

    def run(code):
        def fake(command, **_):
            calls.append(command)
            return type("Done", (), {"returncode": code})()

        return fake

    monkeypatch.setattr(release.subprocess, "run", run(0))
    assert release.source_tag() == release.CARRIED
    source = release.BUNDLES[release.CARRIED][0]
    assert calls[-1] == ["git", "diff", "--quiet", source, "HEAD", "--", *release.INPUTS]
    monkeypatch.setattr(release.subprocess, "run", run(1))
    monkeypatch.setattr(release.firmware, "NAME", "tznprobe-firmware-v2.3.0-pico-w")
    with pytest.raises(ValueError, match="bump the firmware version"):
        release.source_tag()
    monkeypatch.setattr(release.firmware, "NAME", "tznprobe-firmware-v9.9.9-pico-w")
    assert release.source_tag() is None
    monkeypatch.setattr(release.subprocess, "run", run(128))
    with pytest.raises(ValueError, match="full checkout"):
        release.source_tag()


def test_source_and_firmware_actions(tmp_path, monkeypatch, capsys):
    """The workflow parses one line: tag, commit and the three file names."""
    monkeypatch.setattr(release, "DIST", tmp_path)
    tag = f"v{release.VERSION}"
    built = []
    monkeypatch.setattr(release.firmware, "package", built.append)
    monkeypatch.setenv("FIRMWARE_SOURCE", "")
    for action in ("source", "firmware"):
        monkeypatch.setattr(release.sys, "argv", ["release.py", action, tag])
        release.main()
    assert capsys.readouterr().out == "" and built == [tmp_path]
    monkeypatch.setenv("FIRMWARE_SOURCE", release.CARRIED)
    monkeypatch.setattr(release.sys, "argv", ["release.py", "source", tag])
    release.main()
    commit = release.BUNDLES[release.CARRIED][0]
    assert capsys.readouterr().out.split() == [release.CARRIED, commit, *firmware.FILES]
    meta = sample(tmp_path)
    pins = {n: hashlib.sha256((tmp_path / n).read_bytes()).hexdigest() for n in firmware.FILES}
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, (meta["commit"], pins))
    monkeypatch.setattr(release.sys, "argv", ["release.py", "firmware", tag])
    release.main()
    (tmp_path / firmware.FILES[2]).write_text("other notices")
    with pytest.raises(ValueError, match="Pinned"):
        release.main()
    assert built == [tmp_path]


def test_site(tmp_path, monkeypatch):
    # A private fixture exercises the gate without editing the real user guide.
    import test_user_docs as docs

    monkeypatch.setattr(docs, "SITE", docs.SITE)
    monkeypatch.setattr(docs, "PAGES", docs.PAGES)
    root = Path("user-docs")
    shutil.copytree(root, tmp_path / root)
    monkeypatch.chdir(tmp_path)
    tag = f"v{release.VERSION}"
    release.DIST.mkdir()
    assets = [release.filename(tag, t, p) for t in release.TOOLS for p in release.PLATFORMS]
    meta = sample(release.DIST)
    (release.DIST / "release.json").write_text(
        json.dumps(
            {
                "tag": tag,
                "assets": assets + firmware.FILES,
                "firmware": meta,
                "commit": meta["commit"],
            }
        )
    )
    manifest = release.DIST / "release.json"
    original = manifest.read_text()
    wrong = json.loads(original)
    wrong["firmware"]["sha256"] = "ff" * 32
    manifest.write_text(json.dumps(wrong))
    with pytest.raises(ValueError, match="digest"):
        release.guide(tag, tmp_path / "tampered", "test/repo", released=True)
    wrong["bundled_firmware"] = wrong.pop("firmware")
    wrong["firmware_source_tag"] = "v3.0.0"
    manifest.write_text(json.dumps(wrong))
    with pytest.raises(ValueError, match="ambiguous"):
        release.guide(tag, tmp_path / "unknown", "test/repo")
    wrong["firmware_source_tag"] = release.CARRIED
    manifest.write_text(json.dumps(wrong))
    with pytest.raises(ValueError, match="pinned"):
        release.guide(tag, tmp_path / "pinned", "test/repo")
    # A host-only manifest that carries exactly the pinned files builds the guide.
    carried = json.loads(original)
    carried["bundled_firmware"], carried["firmware"] = carried["firmware"], None
    carried["firmware_source_tag"] = release.CARRIED
    names = firmware.FILES
    pins = {n: hashlib.sha256((release.DIST / n).read_bytes()).hexdigest() for n in names}
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, (meta["commit"], pins))
    manifest.write_text(json.dumps(carried))
    for released in (False, True):
        release.guide(tag, tmp_path / f"carried{released}", "test/repo", released=released)
    # An earlier bundle serves only a published release, and only under its own tag.
    monkeypatch.setitem(release.BUNDLES, "v3.1.0", (meta["commit"], pins))
    monkeypatch.setitem(release.BUNDLES, release.CARRIED, (meta["commit"], dict(pins, x="y")))
    carried["firmware_source_tag"] = "v3.1.0"
    manifest.write_text(json.dumps(carried))
    release.guide(tag, tmp_path / "earlier", "test/repo", released=True)
    with pytest.raises(ValueError, match="pinned"):
        release.guide(tag, tmp_path / "earlier-new", "test/repo")
    other = dict(pins, **{names[0]: "ff" * 32})
    monkeypatch.setitem(release.BUNDLES, "v3.1.0", (meta["commit"], other))
    with pytest.raises(ValueError, match="pinned"):
        release.guide(tag, tmp_path / "other-tag", "test/repo", released=True)
    monkeypatch.setitem(release.BUNDLES, "v3.1.0", (meta["commit"], pins))
    notices = release.DIST / names[2]
    kept = notices.read_text()
    notices.write_text("changed notices")
    with pytest.raises(ValueError, match="carried"):
        release.guide(tag, tmp_path / "notices", "test/repo", released=True)
    notices.write_text(kept)
    manifest.write_text(original)
    site = tmp_path / "preview"
    cover = root / "index.html"
    old = cover.read_text()
    cover.write_text(old.replace("labgrid", "fixture").replace("Labgrid", "fixture"))
    with pytest.raises(ValueError):
        release.guide(tag, site, "test/repo")
    cover.write_text(old.replace("<!-- release-download -->", ""))
    with pytest.raises(ValueError, match="cover slot"):
        release.guide(tag, site, "test/repo")
    shutil.rmtree(site)
    cover.write_text(old)
    release.guide(tag, site, "test/repo")
    page = (site / "index.html").read_text()
    release.guide(tag, tmp_path / "live", "test/repo", released=True)
    assert (tmp_path / "live/index.html").read_text() == page
    assert all(f"/releases/download/{tag}/{name}" in page for name in assets + firmware.FILES)
    assert 'id="download" href="#release-downloads"' in page
    assert 'class="download-note"' in page and "<!-- release-download" not in page
    targets = re.findall(r'href="[^"]+/([^"/]+)" data-tool="([^"]+)" data-platform="([^"]+)"', page)
    assert sorted(name for name, _, _ in targets) == sorted(assets)
    assert all(name == release.filename(tag, tool, p) for name, tool, p in targets)
    for name in ("install", "serial-apps"):
        commands = (site / f"{name}.html").read_text()
        archives = re.findall(r"tznprobe-[\w.*-]+-[\w]+(?:\.tar\.gz|\.zip)", commands)
        assert archives
        assert all(archive in assets for archive in archives)
    assert not (site / "tools").exists()
    assert (site / "llms.txt").read_text() == (root / "llms.txt").read_text()
    # main may add or drop archives before the next release: the published
    # guide follows the release's own manifest, a tag build does not.
    older = [a for a in assets if "linux-arm64" not in a]
    older += [f"tznprobe-{tag}-linux-riscv64.zip"]
    older += [f"{tool}-{tag}-macos-x86_64.zip" for tool in release.TOOLS]
    (release.DIST / "release.json").write_text(json.dumps({"tag": tag, "assets": older}))
    with pytest.raises(ValueError, match="manifest"):
        release.guide(tag, tmp_path / "strict", "test/repo")
    release.guide(tag, tmp_path / "older", "test/repo", released=True)
    page = (tmp_path / "older" / "index.html").read_text()
    assert all(f'/{name}"' in page for name in older if "macos-x86_64" not in name)
    assert "-linux-arm64." not in page and "Not available" in page
    assert "<td>linux-riscv64</td>" in page
    assert "macos-x86_64" not in page and "intel" not in page.casefold()
    for bad in (["notes.txt"], [f"tznprobe-{tag}-linux-x86_64.tar.gz"]):
        (release.DIST / "release.json").write_text(json.dumps({"tag": tag, "assets": bad}))
        with pytest.raises(ValueError):
            release.guide(tag, tmp_path / "bad", "test/repo", released=True)
    assert not (site / "README.md").exists()


def test_legacy_bundle_pins_and_current_build():
    """The workflow, the release tool and the apps must name the same image."""
    client = Path("crates/tznprobe-firmware/src/release.rs").read_text()
    for tag, (commit, files) in release.BUNDLES.items():
        uf2 = next(v for k, v in files.items() if k.endswith(".uf2"))
        entry = rf'"{re.escape(tag)}",\s*"{uf2}",\s*"{commit}"'
        assert re.search(entry, client), tag
    workflow = Path(".github/workflows/release.yml").read_text()
    notes = workflow.split("--notes ", 1)[1].split("\n          fi", 1)[0]
    assert "Pico W" in notes and "ESP32-S3 N16R8" in notes
    assert not re.search(r"\b[Ff]irmware v?\d+\.\d+\.\d+", notes)
    assert set(release.BUNDLES[release.CARRIED][1]) >= {"FIRMWARE-NOTICES.txt"}
    assert 'python3 dev/release.py firmware "$TAG"' in workflow
    assert workflow.count('python3 dev/release.py source "$TAG"') == 1
    assert "releases/download/$source/$file" in workflow
    assert (
        '--source-ref "refs/tags/$source"' in workflow and '--source-digest "$commit"' in workflow
    )
    assert workflow.count("FIRMWARE_SOURCE: ${{ needs.validate.outputs.firmware_source }}") == 2
    assert "attestations: read" in workflow
    assert '--signer-workflow "$GITHUB_REPOSITORY/.github/workflows/release.yml"' in workflow
    assert "Name the last firmware release in BUNDLES and CARRIED" in workflow


def test_private_usb_id_cannot_ship(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    p = Path("app/boards/esp32s3_devkitc_esp32s3_procpu.conf")
    p.parent.mkdir(parents=True)
    p.write_bytes(b"CONFIG_PROBE_VID=0x1209\r\nCONFIG_PROBE_PID=0x01\r\n")
    assert firmware.esp_identity() == (0x1209, 1)
    with pytest.raises(ValueError, match="Private USB"):
        firmware.esp_identity(publish=True)
    p.write_text(p.read_text() + "CONFIG_PROBE_PID=0x2222\n")
    with pytest.raises(ValueError, match="ambiguous"):
        firmware.esp_identity(publish=True)


@pytest.mark.parametrize("pid", [0x0002, 0x0FFF, 0x1000, 0x1FFF])
def test_reserved_pid_codes_ranges_cannot_ship(tmp_path, monkeypatch, pid):
    monkeypatch.chdir(tmp_path)
    board = Path("app/boards/esp32s3_devkitc_esp32s3_procpu.conf")
    board.parent.mkdir(parents=True)
    board.write_text(f"CONFIG_PROBE_VID=0x1209\nCONFIG_PROBE_PID={pid:#06x}\n")
    assert firmware.esp_identity() == (0x1209, pid)
    with pytest.raises(ValueError, match="reserved"):
        firmware.esp_identity(publish=True)


@pytest.mark.parametrize(("vid", "pid"), [(0x1209, 0x2000), (0xABCD, 1)])
def test_reserved_range_is_specific_to_pid_codes(tmp_path, monkeypatch, vid, pid):
    monkeypatch.chdir(tmp_path)
    board = Path("app/boards/esp32s3_devkitc_esp32s3_procpu.conf")
    board.parent.mkdir(parents=True)
    board.write_text(f"CONFIG_PROBE_VID={vid:#06x}\nCONFIG_PROBE_PID={pid:#06x}\n")
    assert firmware.esp_identity(publish=True) == (vid, pid)


def test_private_evaluation_scope(monkeypatch):
    monkeypatch.setattr(firmware, "VERSION", "3.1.0")
    monkeypatch.setenv("GITHUB_EVENT_NAME", "push")
    monkeypatch.setenv("GITHUB_REF", "refs/tags/v4.1.0")
    monkeypatch.setenv("TZNPROBE_PRIVATE_EVALUATION", "v4.1.0")
    monkeypatch.setattr(firmware, "usb_ids", lambda _: (0x1209, 1))
    assert firmware.esp_identity(publish=True) == (0x1209, 1)
    for name, value in [
        ("GITHUB_REF", "refs/tags/v4.0.0"),
        ("GITHUB_REF", "refs/tags/v4.1.1"),
        ("GITHUB_REF", "refs/heads/v4.1.0"),
        ("TZNPROBE_PRIVATE_EVALUATION", ""),
        ("GITHUB_EVENT_NAME", "pull_request"),
    ]:
        with monkeypatch.context() as patch:
            patch.setenv(name, value)
            with pytest.raises(ValueError, match="Private USB"):
                firmware.esp_identity(publish=True)
    with monkeypatch.context() as patch:
        patch.setattr(firmware, "VERSION", "3.1.1")
        with pytest.raises(ValueError, match="Private USB"):
            firmware.esp_identity(publish=True)
    monkeypatch.setattr(firmware, "usb_ids", lambda _: (0x1209, 2))
    with pytest.raises(ValueError, match="reserved"):
        firmware.esp_identity(publish=True)
