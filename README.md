# UART Debug Probe

UART Debug Probe is Zephyr firmware that turns a Raspberry Pi Pico W into a composite USB-CDC debug adapter with two UART bridges and an interactive Zephyr shell.

## Quick Start

### Requirements

- Ubuntu 24.04 (tested), Python >= 3.11
- Zephyr SDK 0.17.4 (arm-zephyr-eabi toolchain + host tools)
- Raspberry Pi Pico W with two UART loopback jumpers for full validation

### Workspace Bootstrap

Zephyr works best from a west workspace that keeps the manifest (this repo) next to Zephyr itself:

```
mkdir -p ~/uart-debug-probe-ws
cd ~/uart-debug-probe-ws
git clone <repo-url> uart-debug-probe

python3 -m venv uart-debug-probe/.venv
source uart-debug-probe/.venv/bin/activate
pip install --upgrade pip
pip install -r uart-debug-probe/requirements.txt

west init -l uart-debug-probe
west update
west zephyr-export
pip install -r zephyr/scripts/requirements.txt
```

Install the Zephyr SDK and point the environment at it:

```
mkdir -p ~/.local/opt
cd ~/.local/opt
wget https://github.com/zephyrproject-rtos/sdk-ng/releases/download/v0.17.4/zephyr-sdk-0.17.4_linux-x86_64.tar.xz
tar -xf zephyr-sdk-0.17.4_linux-x86_64.tar.xz
~/.local/opt/zephyr-sdk-0.17.4/setup.sh -t arm-zephyr-eabi

export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR=$HOME/.local/opt/zephyr-sdk-0.17.4
```

Persist these exports in your shell profile or run `source scripts/env.sh` before building.

### Build, Flash, Verify

```
source scripts/env.sh
./scripts/build.sh            # builds app/ for rpi_pico_w (add -c for pristine)
./scripts/flash.sh            # copies zephyr.uf2 to the BOOTSEL drive
```

After the Pico reboots you should see three CDC ACM devices:

- `/dev/ttyACM0` – console + Zephyr shell
- `/dev/ttyACM1` – UART0 bridge (GPIO0/1)
- `/dev/ttyACM2` – UART1 bridge (GPIO8/9)

Confirm enumeration:

```
ls /dev/ttyACM*
python3 -m serial.tools.list_ports
```

Automated smoke tests (requires both UARTs jumpered TX↔RX):

```
./scripts/test-e2e.sh

# For fine-grained control over arguments:
python3 e2e-tests/test_console.py --wait-timeout 10 --timeout 6
python3 e2e-tests/test_uart_bridges.py --wait-timeout 10 --timeout 6
```

The root `requirements.txt` pulls in `e2e-tests/requirements.txt`, so the `pyserial` dependency required by these scripts is installed automatically.

### Zephyr Unit Tests

```
./scripts/test-unit.sh
```

Set `KEEP_TWISTER_OUT=1` if you need to inspect Twister's output directories after the run. Coverage is limited today to lightweight helpers.

### Python & Linting Helpers

```
./scripts/lint.sh
```

All Python tooling (lint, build helpers, Zephyr scripts) is installed via the root `requirements.txt`. The lint script runs Ruff on helper scripts and compiles them with `compileall` to catch syntax regressions.

## Shell Interface

The console endpoint (`/dev/ttyACM0`) exposes Zephyr’s shell with prompt `uart:~$`. Tab completion, history, and context-aware help are enabled. The custom `loopback` command toggles UART loopback diagnostics:

```
uart:~$ loopback on   # start periodic UART loopback shuttling
uart:~$ loopback off  # return to transparent bridge mode
```

When loopback is active the firmware prints `UART0:` and `UART1:` payload confirmations every five seconds.

## Loopback Test Mode

1. Wire UART0 TX↔RX (GPIO0↔GPIO1) and UART1 TX↔RX (GPIO8↔GPIO9).
2. Open the console (e.g. `picocom -b 115200 /dev/ttyACM0`).
3. Run `loopback on` to enable diagnostics; expect alternating `UART0` and `UART1` messages.
4. Run `loopback off` when finished to resume transparent bridging.

Loopback temporarily pauses the bridges so the shell remains responsive while diagnostics run.

## Project Layout

- `app/src/main.c` – entry point, loopback thread, shell command wiring
- `app/src/uart_bridge.c` – dual CDC↔UART bridge implementation
- `app/src/usb_device.c` – Zephyr USBD descriptor plumbing and DTR gate
- `app/include/uart_debug_probe/*.h` – public headers used by tests and modules
- `app/boards/rpi_pico.overlay` – overlay for the non-W Pico
- `app/boards/rpi_pico_w.overlay` – overlay used when building for Raspberry Pi Pico W
- `app/tests/unit/*` – ztest suites that exercise standalone helpers
- `e2e-tests/` – Python end-to-end validation utilities and smoke tests
- `scripts/` – build/flash helpers, lint entry points, and developer task wrappers

## Next Steps

- Grow unit-test coverage around bridge state transitions and USB helpers
- Integrate CI to run `west twister`, `ruff`, and the serial smoke tests (in loopback mode)

If you hit setup issues—especially around Python packages or Zephyr toolchains—please open an issue so we can keep documentation current.
