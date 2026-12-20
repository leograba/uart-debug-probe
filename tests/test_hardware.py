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
    assert len(hw.ports(usb.name)) == 3
    (usb / "product").write_text("tznprobe")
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
    (tmp_path / "guarded").mkdir()
    (tmp_path / "guarded/revision").write_text("abcd")
    monkeypatch.setattr(hw, "image", lambda *_: block())
    monkeypatch.setattr(hw, "mountpoint", Mock(side_effect=[tmp_path, Path("/")]))
    with pytest.raises(RuntimeError, match="changed"):
        hw.flash(tmp_path, "2-1", True)
    assert not (tmp_path / "probe.uf2").exists()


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


def test_boot_volume_must_belong_to_selected_usb_device(usb, monkeypatch, tmp_path):
    (usb / "idProduct").write_text("0003")
    mounted = tmp_path / "RPI-RP2"
    mounted.mkdir()
    marker = mounted / "INFO_UF2.TXT"
    marker.write_text("Board-ID: RPI-RP2\n")
    links = tmp_path / "blocks"
    links.mkdir()
    other = tmp_path / "other"
    other.mkdir()
    monkeypatch.setattr(hw, "BLOCK", links)
    partition = links / "8:1"
    partition.symlink_to(other / "partition")
    mount = f"1 2 8:1 / {mounted} rw - vfat /dev/mock rw"
    original = Path.read_text

    def read(path):
        return mount if path == Path("/proc/self/mountinfo") else original(path)

    monkeypatch.setattr(Path, "read_text", read)
    with pytest.raises(RuntimeError, match="BOOTSEL"):
        hw.mountpoint(usb.name)
    partition.unlink()
    partition.symlink_to(usb / "storage/partition")
    assert hw.mountpoint(usb.name) == mounted
    marker.write_text("Board-ID: RP2350\n")
    with pytest.raises(RuntimeError, match="BOOTSEL"):
        hw.mountpoint(usb.name)
    marker.write_text("Board-ID: RPI-RP2\n")
    mount = mount.replace(" rw -", " ro -")
    with pytest.raises(RuntimeError, match="BOOTSEL"):
        hw.mountpoint(usb.name)


@pytest.mark.parametrize("revision", ["abcd", "old"])
def test_flash_checks_boot_after_sync_disconnect(tmp_path, monkeypatch, revision):
    import errno
    from contextlib import nullcontext

    (tmp_path / "normal").mkdir()
    (tmp_path / "normal/revision").write_text("abcd")
    monkeypatch.setattr(hw, "image", lambda *_: block())
    monkeypatch.setattr(hw, "mountpoint", lambda *_: tmp_path)
    monkeypatch.setattr(hw.os, "fsync", Mock(side_effect=OSError(errno.EIO, "ejected")))
    monkeypatch.setattr(hw, "ports", lambda *_: (tmp_path,))
    monkeypatch.setattr(hw, "connect", lambda *_: nullcontext())
    monkeypatch.setattr(hw, "identify", lambda *_: f"rev={revision} image=normal")
    if revision == "abcd":
        hw.flash(tmp_path, "2-1", False)
    else:
        with pytest.raises(RuntimeError, match="differs"):
            hw.flash(tmp_path, "2-1", False)


@pytest.mark.parametrize(
    "status",
    [
        "mode=external",
        "led=unknown pulses=7 errors=1 rc=-5",
        "led=on pulses=7 errors=1 rc=0",
        "led=off pulses=7 errors=0 rc=-5",
    ],
)
def test_led_errors_are_never_a_success(status):
    with pytest.raises(RuntimeError, match="LED"):
        hw.led_state(status)


def test_blink_requires_repeat_and_both_levels(monkeypatch):
    reports = ["on pulses=20", "on pulses=21", "off pulses=21", "on pulses=22"]
    read = Mock(side_effect=[f"led={r} errors=0 rc=0" for r in reports])
    monkeypatch.setattr(hw, "command", read)
    monkeypatch.setattr(hw.time, "sleep", Mock())
    hw.check_blink(Mock(), 14)
    assert read.call_count == 4


def test_pairing_region_is_reserved():
    # First block beyond the application partition, even if the UF2 is contiguous.
    with pytest.raises(RuntimeError, match="size"):
        hw.validate_uf2(bytes(2 * 0x1FC000 + 512))
