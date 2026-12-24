"""Synthetic checks only. No USB device is enumerated or opened."""

from unittest.mock import Mock

import pytest
import s3_lab


def test_select_exact_experiment(tmp_path):
    path = tmp_path / "1-3.4"
    path.mkdir()
    for key, value in {
        "idVendor": "1209",
        "idProduct": "0001",
        "product": "S3 transport experiment",
        "busnum": "1",
        "devnum": "5",
    }.items():
        (path / key).write_text(value + "\n")
    assert s3_lab.identify(path.name, tmp_path) == (1, 5)
    (path / "product").write_text("Other device")
    with pytest.raises(RuntimeError):
        s3_lab.identify(path.name, tmp_path)
    for invalid in ("ttyACM0", "/dev/ttyUSB0", "../1-3.4", "1-*"):
        with pytest.raises(ValueError):
            s3_lab.identify(invalid, tmp_path)


def test_mux_checks_all_channels_and_management():
    frames = []
    stream = Mock()

    def send(data):
        frames.append(data)
        return len(data)

    def recv(count):
        frame = frames[-1]
        assert count == len(frame) == 64
        if frame[0] == 3:
            return frame[:2] + bytes([7]) + frame[3:]
        return frame

    stream.write.side_effect = send
    stream.read.side_effect = recv
    s3_lab.exercise(stream, True)
    assert [tuple(f[:2]) for f in frames] == [
        (channel, seq) for seq in range(64) for channel in range(4)
    ]


@pytest.mark.parametrize("sent,reply", [(2, b"abc"), (3, b"ab"), (3, b"acb")])
def test_loss_is_fatal(sent, reply):
    stream = Mock()
    stream.write.return_value = sent
    stream.read.return_value = reply
    with pytest.raises(RuntimeError):
        s3_lab.exchange(stream, b"abc", b"abc")
    stream.write.assert_called_once()


@pytest.mark.parametrize("name", s3_lab.BUILDS)
def test_build_never_flashes(name, tmp_path):
    run = Mock()
    s3_lab.build(run, tmp_path, tmp_path, name)
    run.assert_called_once()
    args = run.call_args.args
    assert args[:2] == ("west", "build")
    assert args[args.index("-b") + 1] == s3_lab.BOARD
    assert "flash" not in args
