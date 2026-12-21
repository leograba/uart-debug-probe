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
    monkeypatch.setenv("GITHUB_SHA", "ff" * 20)
    with pytest.raises(ValueError, match="Unexpected firmware commit"):
        release.manifest(tag)
    monkeypatch.setenv("GITHUB_SHA", meta["commit"])
    release.manifest(tag)
    data = json.loads((tmp_path / "release.json").read_text())
    assert len(data["assets"]) == 13 and data["firmware"] == meta
    assert len((tmp_path / "SHA256SUMS").read_text().splitlines()) == 14
    image = tmp_path / firmware.FILES[0]
    image.write_bytes(image.read_bytes().replace(b"normal", b"danger"))
    with pytest.raises(ValueError):
        firmware.verify(tmp_path)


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
    wrong["firmware_source_tag"] = "v3.1.0"
    monkeypatch.setitem(release.PIN, "tznprobe-firmware-v2.1.0-pico-w.uf2", "ff" * 32)
    manifest.write_text(json.dumps(wrong))
    with pytest.raises(ValueError, match="pinned"):
        release.guide(tag, tmp_path / "pinned", "test/repo")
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
    older = [a for a in assets if "macos-x86_64" not in a] + [f"tznprobe-{tag}-linux-riscv64.zip"]
    (release.DIST / "release.json").write_text(json.dumps({"tag": tag, "assets": older}))
    with pytest.raises(ValueError, match="manifest"):
        release.guide(tag, tmp_path / "strict", "test/repo")
    release.guide(tag, tmp_path / "older", "test/repo", released=True)
    page = (tmp_path / "older" / "index.html").read_text()
    assert all(f'/{name}"' in page for name in older)
    assert "macos-x86_64" not in page and "Not available" in page
    for bad in (["notes.txt"], [f"tznprobe-{tag}-linux-x86_64.tar.gz"]):
        (release.DIST / "release.json").write_text(json.dumps({"tag": tag, "assets": bad}))
        with pytest.raises(ValueError):
            release.guide(tag, tmp_path / "bad", "test/repo", released=True)
    assert not (site / "README.md").exists()
