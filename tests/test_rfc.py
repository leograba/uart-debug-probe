import socket
import subprocess
from concurrent.futures import ThreadPoolExecutor

import pytest
import serial


@pytest.fixture(scope="module")
def codec(tmp_path_factory):
    exe = tmp_path_factory.mktemp("rfc") / "echo"
    subprocess.run(
        [
            "gcc",
            "-Wall",
            "-Werror",
            "-Iapp/src",
            "app/src/rfc2217.c",
            "tests/rfc_echo.c",
            "-o",
            exe,
        ],
        check=True,
    )
    return exe


def serve(listener, codec):
    listener.settimeout(5)
    conn, _ = listener.accept()
    with conn:
        subprocess.run([codec], stdin=conn, stdout=conn, timeout=12, check=True)


def test_pyserial_negotiates_binary_and_changes_line(codec):
    with socket.create_server(("127.0.0.1", 0)) as listener, ThreadPoolExecutor(1) as pool:
        task = pool.submit(serve, listener, codec)
        url = f"rfc2217://127.0.0.1:{listener.getsockname()[1]}"
        with serial.serial_for_url(url, timeout=3) as uart:
            uart.baudrate = 115200
            uart.bytesize = 7
            uart.parity = "E"
            uart.stopbits = 2
            uart.dtr = False
            uart.dtr = True
            message = bytes(range(256)) * 4 + b"\xff\xff\x00"
            uart.write(message)
            assert uart.read(len(message)) == message
        task.result()


NEGOTIATE = bytes.fromhex("fffb2c fffd2c fffb00 fffd00")


@pytest.mark.parametrize(
    "bad",
    [
        b"data",
        b"\xff\xff",
        b"\xff\xfa,\x01\xff\xf0",
        NEGOTIATE + b"\xff\xfa,\x01abcd\xff\xff",
        NEGOTIATE + b"\xff\xfa,\x01abcdef",
    ],
)
def test_reject_plain_data_or_malformed_commands(codec, bad):
    assert subprocess.run([codec], input=bad, capture_output=True, timeout=2).returncode == 1


def test_escaped_baud_and_unknown_suboption(codec):
    query = bytes.fromhex("fffa 2c01 0001ffff00 fff0")
    result = subprocess.run(
        [codec],
        input=NEGOTIATE + b"\xff\xfa!junk\xff\xf0" + query,
        capture_output=True,
        check=True,
        timeout=2,
    )
    assert result.stdout.endswith(bytes.fromhex("fffa 2c65 0001ffff00 fff0"))
