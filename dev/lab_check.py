"""Isolated host service and stock driver tests. Never touch real probes."""

import asyncio
import json
import os
import subprocess
import tempfile
import time
from http.client import HTTPConnection
from pathlib import Path

from control_check import exercise


def grid(folder, *args):
    from labgrid import Environment

    path = folder / "lab.yaml"
    path.write_bytes(
        subprocess.check_output(["tznprobe", "labgrid", "export", "dut", *args], timeout=5)
    )
    return Environment(str(path)).get_target("main")


def lava(board):
    import shlex

    from jinja2 import Environment, FileSystemLoader
    from lava_common.schemas.device import validate
    from lava_dispatcher.device import DeviceDict

    root = Path(os.environ["LAVA_ROOT"])
    env = Environment(loader=FileSystemLoader(root / "usr/share/lava-server/device-types"))
    snippet = subprocess.check_output(
        ["tznprobe", "lava", "export", "dut", "--recovery"], text=True, timeout=5
    )
    rendered = env.from_string('{% extends "beaglebone-black.jinja2" %}\n' + snippet).render(
        connection_command="synthetic", device_type="test"
    )
    device = DeviceDict.from_yaml_str(rendered)
    validate(device)
    strap = device["commands"]["users"]["recovery"]
    for cmd in [
        device["commands"]["power_off"],
        strap["do"],
        device.power_command,
        strap["undo"],
        device.hard_reset_command,
    ]:
        subprocess.run(shlex.split(cmd), check=True, timeout=5, stdout=-1)
    assert board.frames[-5:] == [2, 4, 1, 5, 3]
    print("LAVA dispatcher, device schema and recovery cleanup passed")


def checks(board):
    folder = Path(os.environ["TZNPROBE_HOME"])
    secret = folder / "service.key"
    cmd = [
        "tznprobe",
        "serve",
        "dut",
        "--via",
        "wifi",
        "--port",
        "18787",
        "--token-file",
        secret,
        "--control",
        "--isolated-worker-port",
        "18788",
    ]
    with subprocess.Popen(cmd) as service:
        try:
            for _ in range(80):
                if any(board.lease):
                    time.sleep(0.25)
                    break
                assert service.poll() is None
                time.sleep(0.05)
            assert any(board.lease)
            auth = {"Authorization": "Bearer " + secret.read_text()}

            def call(route, status=200, method="GET", body=None, headers=None, worker=False):
                connection = HTTPConnection("127.0.0.1", 18788 if worker else 18787, timeout=5)
                try:
                    connection.request(
                        method, "/v1/" + route, body, auth if headers is None else headers
                    )
                    response = connection.getresponse()
                    assert response.status == status, (route, response.status)
                    return response.read()
                finally:
                    connection.close()

            call("health", 401, headers={})
            call("health", 401, headers={**auth, "Host": "evil.invalid"})
            call("health", 401, headers={**auth, "Origin": "null"})
            call("health", 404, worker=True, headers={})
            assert json.loads(call("targets")) == ["dut"]
            spec = json.loads(call("openapi.json"))
            assert len(spec["paths"]) == 11 and spec["components"]["schemas"]["Action"]["oneOf"]
            root = "targets/dut/"
            call(root + "power", 400, "PUT", b"on")
            call(root + "preview", 404, "POST", b'{"action":"on"}', worker=True)
            assert board.frames == [13]
            ident = json.loads(call(root + "preview", 200, "POST", b'{"action":"on"}'))["preview"][
                "id"
            ]
            call(root + "operations", 200, "POST", str(ident))
            call(root + "operations", 409, "POST", str(ident))
            assert json.loads(call(f"operations/{ident}"))["applied"]["supply"]
            assert call(root + "power", worker=True, headers={}) == b"1"
            assert call(root + "power", 200, "PUT", b"0", {}, True) == b"0"
            assert board.frames == [13, 1, 2]
            assert subprocess.run(
                ["tznprobe", "power", "on", "dut", "--yes"], capture_output=True, timeout=5
            ).returncode
            target = grid(folder, "--worker-port", "18788")
            power = target.get_driver("NetworkPowerDriver")
            power.on()
            assert power.get()
            power.off()
            assert not power.get()
            strap = target.get_driver("HttpDigitalOutputDriver", name="recovery")
            strap.set(True)
            assert strap.get()
            strap.set(False)
            assert not strap.get()
            target.get_driver("DigitalOutputResetDriver").reset()
            assert board.frames[-6:] == [1, 2, 4, 5, 6, 7]
            target.cleanup()
            deadline = time.monotonic() + 14
            while 14 not in board.frames:
                assert time.monotonic() < deadline
                assert call(root + "power", worker=True, headers={}) == b"0"
                time.sleep(0.1)
            secret.unlink()
            assert service.wait(timeout=5) == 0
            assert not any(board.lease)
            for extra in [[], ["--control", "--reserve"]]:
                with subprocess.Popen(cmd[:-3] + extra) as private:
                    try:
                        for _ in range(80):
                            assert private.poll() is None
                            if (
                                secret.exists()
                                and secret.stat().st_size == 64
                                and bool(extra) == any(board.lease)
                            ):
                                break
                            time.sleep(0.05)
                        assert bool(extra) == any(board.lease)
                        time.sleep(0.2)
                        call("health", 401, headers=auth)
                        credential = {"Authorization": "Bearer " + secret.read_text()}
                        call("health", headers=credential)
                        if not extra:
                            call(root + "power", 403, "PUT", b"1", credential)
                        else:
                            call(root + "power", 200, "PUT", b"0", credential)
                    finally:
                        private.terminate()
                        assert private.wait(timeout=6) == 0
                        assert not any(board.lease)
                        secret.unlink()
            print("Read-only default, bearer-only reservation, rotation and SIGTERM passed")
            target = grid(folder)
            target.get_driver("ExternalPowerDriver").cycle()
            assert board.frames[-1] == 3
            target.cleanup()
            print("labgrid stock power, digital outputs, reset and external commands passed")
            if "LAVA_ROOT" in os.environ:
                lava(board)
            print("REST authentication, scope, stale approval, reservation and revocation passed")
        finally:
            if service.poll() is None:
                service.terminate()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        asyncio.run(exercise(Path(directory), checks))
