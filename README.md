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

python3.11 -m venv uart-debug-probe/.venv
source uart-debug-probe/.venv/bin/activate
pip install --upgrade pip setuptools wheel
pip install west ninja

west init -l uart-debug-probe
west update
west zephyr-export
pip install -r zephyr/scripts/requirements.txt
```

Download and install the Zephyr SDK, then point the build system at it:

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
python3 scripts/test_console.py --wait-timeout 10 --timeout 6
python3 scripts/test_uart_bridges.py --wait-timeout 10 --timeout 6
```

### Zephyr Unit Tests

```
source scripts/env.sh
west twister -T app/tests/unit --inline-logs
```

Reports appear under `twister-out/`. Coverage is limited today to lightweight helpers.

## Shell Interface

The console interface (`/dev/ttyACM0`) provides a Zephyr shell with character echo and command completion. When you connect to the console, you'll see a prompt:

```
uart:~$ 
```

### Available Commands

Use the `help` command to list all available shell commands:

```
uart:~$ help
Please press the <Tab> button to see all available commands.
You can also use the <Tab> button to prompt or auto-complete all commands or its subcommands.
You can try to call commands with <-h> or <--help> parameter for more information.

Shell commands:
  clear    :Clear screen.
  device   :Device commands
  help     :Prints the help message.
  history  :Command history.
  loopback :UART loopback test commands
  resize   :Console gets terminal screen size or assumes default in case the readout fails. It must be executed after each terminal width change to ensure correct text display.
  shell    :Useful, not Unix-like shell commands.
```

### Loopback Commands

The `loopback` command group controls the UART loopback test mode:

```
uart:~$ loopback
loopback - UART loopback test commands
Subcommands:
  on   :Enable loopback test mode
  off  :Disable loopback test mode
```

## Project Layout Highlights

- `app/src/hello_message.c` – testable string provider for the hello banner
- `app/src/main.c` – Zephyr entry point that manages USB CDC, loopback mode, UART shuttling, and shell command registration
- `app/tests/unit/hello_message` – ztest suite validating the banner helper
- `app/boards/rpi_pico_rp2040_w.overlay` – devicetree changes that route console output over USB CDC ACM and enable UART1 on GPIO 8/9

## Helper Scripts

- `scripts/flash.sh` – helper that copies the UF2 after an optional 1200‑baud BOOTSEL trigger.
- `scripts/build.sh` – convenience wrapper around `west build -b rpi_pico_w app`. Pass `-c` or `--clean` to force a pristine build (equivalent to `-p always`). This script automatically sources `scripts/env.sh`, so ensure that file is configured correctly.
- `scripts/test_console.py` – drives the console CDC endpoint (`/dev/ttyACM0`), toggles loopback on/off, and ensures the expected acknowledgements and diagnostics are printed.
- `scripts/test_loopback.py` – legacy regression check that interacts with the console to enable loopback and wait for UART diagnostics (useful for quick spot checks).
- `scripts/test_uart_bridges.py` – comprehensive UART bridge validator: confirms transparent echo behaviour on ACM1/ACM2, then enables loopback diagnostics and verifies the periodic status messages.

## Loopback Test Mode

The Pico exposes both hardware UARTs on their default pins (UART0 → GPIO0/1, UART1 → GPIO8/9). To exercise the loopback diagnostics:

1. Wire UART0 TX ↔ RX (GPIO0 ↔ GPIO1) and UART1 TX ↔ RX (GPIO8 ↔ GPIO9). Leave the USB cable attached for power and CDC access.
2. Flash the firmware and open the USB CDC port (for example `picocom -b 115200 /dev/ttyACM0`).
3. You'll see the shell prompt `uart:~$` with character echo enabled - you can now see what you type.
4. Type `loopback on` and press Enter to enable the test mode. The firmware prints `Loopback mode enabled` and immediately starts exercising both UARTs.
5. Every 5 seconds you should see lines such as `UART0: UART Debug Probe Loopback` and `UART1: UART Debug Probe Loopback` on the host terminal, confirming that each UART successfully received the injected payload.
6. Type `loopback off` and press Enter to return to normal operation; the firmware prints `Loopback mode disabled` and the periodic loopback messages stop.
7. Use the `help` command at any time to see all available commands and options.

The shell interface provides command history (use arrow keys), tab completion, and help text for all commands.

## Next Steps

- Expand unit test coverage beyond the basic message helper
- Begin scaffolding for wireless transports once USB path is stable

Please open an issue if you hit setup problems—especially around Python versioning or missing host libraries—so the docs can evolve with real-world experience.
