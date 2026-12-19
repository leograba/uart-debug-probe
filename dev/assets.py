"""Fetch only the pinned browser resources. No package scripts or CDN at runtime."""

import base64
import hashlib
import subprocess
import tarfile
from pathlib import Path

PACKAGES = (
    (
        "xterm",
        "6.0.0",
        "TQwDdQGtwwDt+2cgKDLn0IRaSxYu1tSUjgKarSDkUM0ZNiSRXFpjxEsvc/Zgc5kq5omJ+V0a8/kIM2WD3sMOYg==",
        ("lib/xterm.js", "css/xterm.css", "LICENSE"),
    ),
    (
        "addon-fit",
        "0.11.0",
        "jYcgT6xtVYhnhgxh3QgYDnnNMYTcf8ElbxxFzX0IZo+vabQqSPAjC3c1wJrKB5E19VwQei89QCiZZP86DCPF7g==",
        ("lib/addon-fit.js", "LICENSE"),
    ),
)


def setup(folder):
    folder.mkdir(parents=True, exist_ok=True)
    for name, version, integrity, files in PACKAGES:
        archive = folder / f"{name}-{version}.tgz"
        digest = base64.b64decode(integrity)
        if not archive.exists() or hashlib.sha512(archive.read_bytes()).digest() != digest:
            url = f"https://registry.npmjs.org/@xterm/{name}/-/{archive.name}"
            subprocess.run(["curl", "-fsSL", "--retry", "3", "-o", archive, url], check=True)
        if hashlib.sha512(archive.read_bytes()).digest() != digest:
            raise RuntimeError(f"Integrity check failed for {name}")
        with tarfile.open(archive) as bundle:
            for member in files:
                target = f"{name}.LICENSE" if member == "LICENSE" else Path(member).name
                with bundle.extractfile("package/" + member) as src:
                    (folder / target).write_bytes(src.read())
