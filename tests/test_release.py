"""No network, tag creation or uploads. Use disposable asset fixtures."""

import hashlib
import json
import re
import shutil
from pathlib import Path

import pytest
import release


@pytest.mark.parametrize("tag", ["latest", "v0.0.0", "v3.0.0x", "v3.0.0-rc.0", "v3.0.0+meta"])
def test_no_unqualified_release(tag):
    with pytest.raises(ValueError):
        release.validate(tag)


def test_release_tag():
    assert release.validate(f"v{release.VERSION}")
    assert not release.validate(f"v{release.VERSION}-rc.1")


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
    release.manifest(tag)
    assert len(json.loads((tmp_path / "release.json").read_text())["assets"]) == 10
    assert len((tmp_path / "SHA256SUMS").read_text().splitlines()) == 11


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
    (release.DIST / "release.json").write_text(json.dumps({"tag": tag, "assets": assets}))
    site = tmp_path / "preview"
    cover = root / "index.html"
    old = cover.read_text()
    cover.write_text(old.replace("labgrid", "fixture").replace("Labgrid", "fixture"))
    with pytest.raises(ValueError):
        release.guide(tag, site, "test/repo")
    cover.write_text(old)
    release.guide(tag, site, "test/repo")
    page = (site / "index.html").read_text()
    assert all(f"/releases/download/{tag}/{name}" in page for name in assets)
    for name in ("install", "serial-apps"):
        commands = (site / f"{name}.html").read_text()
        archives = re.findall(r"tznprobe-[\w.*-]+-[\w]+(?:\.tar\.gz|\.zip)", commands)
        assert archives
        assert all(archive in assets for archive in archives)
    assert not (site / "tools").exists()
    assert not (site / "README.md").exists()
