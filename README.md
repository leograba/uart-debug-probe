# UART Debug Probe

UART Debug Probe is a Zephyr-based firmware for turning a Raspberry Pi Pico W into a USB serial (and later wireless) debug adapter.

## Host and Hardware Requirements

- Ubuntu 24.04 (tested)
- Raspberry Pi Pico W connected in USB BOOTSEL mode for flashing
- Zephyr SDK 0.17.4 (arm-zephyr-eabi toolchain + host tools)
- Python ≥ 3.11 (Zephyr 4.0 requires pattern matching in the build tools)

## Workspace Layout

Zephyr recommends working out of a west workspace that contains both the Zephyr sources and your application manifest. The commands below assume:

```
~/uart-debug-probe-ws/.west
~/uart-debug-probe-ws/zephyr
~/uart-debug-probe-ws/modules/...
~/uart-debug-probe-ws/uart-debug-probe    ← this repository
```

## First-Time Setup

```
mkdir -p ~/uart-debug-probe-ws
cd ~/uart-debug-probe-ws
git clone <repo-url> uart-debug-probe

# Create a Python 3.11 virtual environment
python3.11 -m venv uart-debug-probe/.venv
source uart-debug-probe/.venv/bin/activate
pip install --upgrade pip setuptools wheel
pip install west ninja

# Fetch Zephyr and modules via the manifest in this repo
west init -l uart-debug-probe
west update
west zephyr-export

# Install Zephyr build/test requirements
pip install -r zephyr/scripts/requirements.txt
```

### Toolchain

Download and install the Zephyr SDK, then point the build system at it:

```
mkdir -p ~/.local/opt
cd ~/.local/opt
wget https://github.com/zephyrproject-rtos/sdk-ng/releases/download/v0.17.4/zephyr-sdk-0.17.4_linux-x86_64.tar.xz
tar -xf zephyr-sdk-0.17.4_linux-x86_64.tar.xz
~/.../zephyr-sdk-0.17.4/setup.sh -t arm-zephyr-eabi

export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR=$HOME/.local/opt/zephyr-sdk-0.17.4
```

Persist the two `export` lines in your shell profile or source them before every build (for convenience you can drop them in `scripts/env.sh` and `source scripts/env.sh`).

## Running Tests

Unit tests use Zephyr’s ztest framework. Run them from the workspace root:

```
source uart-debug-probe/.venv/bin/activate
export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR=$HOME/.local/opt/zephyr-sdk-0.17.4
west twister -T uart-debug-probe/app/tests/unit --inline-logs
```

This command builds and executes every unit suite on the 64-bit native simulator target and writes reports under `twister-out/`.

## Building for Raspberry Pi Pico W

```
source uart-debug-probe/.venv/bin/activate
export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR=$HOME/.local/opt/zephyr-sdk-0.17.4
west build -b rpi_pico_w -p always uart-debug-probe/app
```

The UF2 image appears at `build/zephyr/zephyr.uf2`.

## Flashing and Verifying

1. Hold BOOTSEL on the Pico and plug it in. If you just added yourself to the `dialout` group, start a new shell (or wrap the commands in `newgrp dialout <<'EOF' ... EOF'`) before running the helper script so the new permissions take effect.
2. Confirm the mass-storage device: `ls /media/$USER/RPI-RP2`.
3. Copy the UF2: `cp build/zephyr/zephyr.uf2 /media/$USER/RPI-RP2/` (or simply run `source scripts/env.sh && ./scripts/flash.sh`).
4. The board reboots automatically and enumerates as a USB CDC device (`/dev/ttyACM*`).
5. Open the port (e.g. `minicom -b 115200 -D /dev/ttyACM0`). The firmware waits for DTR before printing, so opening the terminal is sufficient to trigger output.
6. Expected line: `UART Debug Probe: hello world`.

If the device does not enumerate, power-cycle while holding BOOTSEL and re-copy the UF2.

## USB Composite Interfaces

After flashing the composite firmware the host should expose three CDC ACM devices:

- `/dev/ttyACM0` – console and command channel (Zephyr shell interface)
- `/dev/ttyACM1` – transparent bridge to UART0 (GPIO0/1)
- `/dev/ttyACM2` – transparent bridge to UART1 (GPIO8/9)

Quick checks:

```
ls /dev/ttyACM*
python3 -m serial.tools.list_ports
```

Automated validation (requires UART0/1 TX↔RX jumpers):

```
python3 scripts/test_console.py --wait-timeout 10 --timeout 6
python3 scripts/test_uart_bridges.py --wait-timeout 10 --timeout 6
```

The first script exercises the console endpoint; the second verifies both transparent bridges and loopback diagnostics.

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
