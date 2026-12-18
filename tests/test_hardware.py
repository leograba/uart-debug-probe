"""No real USB devices or serial ports are used by this suite."""

import hashlib
import struct
from pathlib import Path
from unittest.mock import Mock

import hardware as hw
import pytest


def block():
    data = bytearray(512)
    struct.pack_into(
        "<8I", data, 0, 0x0A324655, 0x9E5D5157, 0x2000, 0x10000000, 256, 0, 1, 0xE48BFF56
    )
    struct.pack_into("<I", data, 508, 0x0AB16F30)
    return data


@pytest.mark.parametrize("offset", [0, 4, 8, 12, 16, 20, 24, 28, 508])
def test_reject_corrupt_uf2(offset):
    data = block()
    data[offset] ^= 1
    with pytest.raises(RuntimeError):
        hw.validate_uf2(data)


@pytest.mark.parametrize("data", [b"", b"short", block() + block(), bytes(4194305)])
def test_size_and_sequence(data):
    with pytest.raises(RuntimeError):
        hw.validate_uf2(data)


def test_artifacts(tmp_path):
    folder = tmp_path / "normal/zephyr"
    folder.mkdir(parents=True)
    config = folder / ".config"
    cfg = 'CONFIG_BOARD_TARGET="rpi_pico/rp2040/w"\n# CONFIG_PROBE_GUARDED is not set'
    config.write_text(cfg)
    data = block()
    (folder / "zephyr.uf2").write_bytes(data)
    (folder / "zephyr.uf2.sha256").write_text(hashlib.sha256(data).hexdigest() + "  zephyr.uf2\n")
    assert hw.image(tmp_path, False) == data
    config.write_text(cfg.replace("rp2040", "rp2350"))
    with pytest.raises(RuntimeError, match="board"):
        hw.image(tmp_path, False)
    config.write_text(cfg.replace("# CONFIG_PROBE_GUARDED is not set", "CONFIG_PROBE_GUARDED=y"))
    with pytest.raises(RuntimeError, match="variant"):
        hw.image(tmp_path, False)
    config.write_text(cfg)
    (folder / "zephyr.uf2").write_bytes(b"other")
    with pytest.raises(RuntimeError, match="checksum"):
        hw.image(tmp_path, False)


@pytest.fixture
def usb(tmp_path, monkeypatch):
    monkeypatch.setattr(hw, "USB", tmp_path)
    monkeypatch.setattr(hw, "TTY", tmp_path / "tty")
    root = tmp_path / "2-1"
    root.mkdir()
    for k, v in {
        "idVendor": "2e8a",
        "idProduct": "0004",
        "product": "UART Debug Probe",
        "serial": "abcd",
    }.items():
        (root / k).write_text(v)
    for n, role in zip((5, 1, 4, 0), [*hw.ROLES, "unrelated"], strict=True):
        tty = hw.TTY / f"ttyACM{n}"
        tty.mkdir(parents=True)
        interface = (root if n else tmp_path) / str(n)
        interface.mkdir()
        (interface / "interface").write_text(role)
        (tty / "device").symlink_to(interface)
    return root


def test_select_by_topology_and_label(usb):
    assert hw.ports(usb.name) == ("/dev/ttyACM5", "/dev/ttyACM1", "/dev/ttyACM4")
    (usb / "4/interface").write_text(hw.ROLES[0])
    with pytest.raises(RuntimeError, match="duplicate"):
        hw.ports(usb.name)


@pytest.mark.parametrize("key", ["idVendor", "idProduct", "product", "serial"])
def test_reject_wrong_identity(usb, key):
    (usb / key).write_text("")
    with pytest.raises(RuntimeError):
        hw.ports(usb.name)


def test_mount_disappears_before_write(tmp_path, monkeypatch):
    monkeypatch.setattr(hw, "image", lambda *_: block())
    monkeypatch.setattr(hw, "mountpoint", Mock(side_effect=[tmp_path, Path("/")]))
    with pytest.raises(RuntimeError, match="changed"):
        hw.flash(tmp_path, "2-1", True)
    assert not list(tmp_path.iterdir())


def test_missing_device_deadline():
    with pytest.raises(RuntimeError, match="Timeout"):
        hw.wait_for(Mock(side_effect=FileNotFoundError), "2-1", timeout=0)


def test_console_fragments():
    stream = Mock(in_waiting=8)
    stream.read.side_effect = [b"\x1b[32mua", b"rt:~$ "]
    assert "uart:~$" in hw.receive(stream, ["uart:~$"])
    with pytest.raises(RuntimeError, match="Expected"):
        hw.receive(stream, ["missing"], timeout=0)


def test_devices_does_not_open_ports(usb, monkeypatch, capsys):
    serial_open = Mock(side_effect=AssertionError)
    monkeypatch.setattr(hw.serial, "Serial", serial_open)
    hw.devices()
    out = capsys.readouterr().out
    assert usb.name in out and "ttyACM0" not in out
    serial_open.assert_not_called()


def test_bootsel_holds_dtr_until_rom_mount(usb, monkeypatch):
    from contextlib import contextmanager
    from types import SimpleNamespace

    connected = False

    @contextmanager
    def connection(_):
        nonlocal connected
        connected = True
        yield Mock()
        connected = False

    def wait(*_):
        assert connected
        return "ROM"

    monkeypatch.setattr(hw, "connect", connection)
    monkeypatch.setattr(hw, "identify", Mock())
    monkeypatch.setattr(hw, "wait_for", wait)
    hw.dispatch(SimpleNamespace(cmd="bootsel", port=usb.name), None)
    assert not connected
