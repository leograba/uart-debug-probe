# UART Debug Probe

UART Debug Probe is a Zephyr-based firmware for turning a Raspberry Pi Pico W into a USB serial (and later wireless) debug adapter. The initial milestone is a “hello world” baseline which proves out the toolchain, board support, and host ↔ target workflow.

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
west twister -p native_sim/native/64 -T uart-debug-probe/app/tests/unit/hello_message
```

This builds and executes the suite on the 64-bit native simulator target. A passing run prints a summary with 1/1 tests passed.

## Building for Raspberry Pi Pico W

```
source uart-debug-probe/.venv/bin/activate
export ZEPHYR_TOOLCHAIN_VARIANT=zephyr
export ZEPHYR_SDK_INSTALL_DIR=$HOME/.local/opt/zephyr-sdk-0.17.4
west build -b rpi_pico_w -p always uart-debug-probe/app
```

The UF2 image appears at `build/zephyr/zephyr.uf2`.

## Flashing and Verifying

1. Hold BOOTSEL on the Pico and plug it in (or use a 1200‑baud CDC connection close to trigger BOOTSEL thanks to `CONFIG_BOOTLOADER_BOSSA=y`).
2. Confirm the mass-storage device: `ls /media/$USER/RPI-RP2`.
3. Copy the UF2: `cp build/zephyr/zephyr.uf2 /media/$USER/RPI-RP2/`.
4. The board reboots automatically and enumerates as a USB CDC device (`/dev/ttyACM*`).
5. Open the port (e.g. `minicom -b 115200 -D /dev/ttyACM0`). The firmware waits for DTR before printing, so opening the terminal is sufficient to trigger output.
6. Expected line: `UART Debug Probe: hello world`.

If the device does not enumerate, power-cycle while holding BOOTSEL and re-copy the UF2.

## Project Layout Highlights

- `app/src/hello_message.c` – testable string provider for the hello banner
- `app/src/main.c` – Zephyr entry point, USB CDC bring-up and banner print
- `app/tests/unit/hello_message` – ztest suite validating the banner helper
- `app/boards/rpi_pico_rp2040_w.overlay` – devicetree changes that route console output over USB CDC ACM

## Next Steps

- Automate BOOTSEL entry (e.g. host utility or CDC control integration)
- Expand unit test coverage beyond the basic message helper
- Begin scaffolding for wireless transports once USB path is stable

Please open an issue if you hit setup problems—especially around Python versioning or missing host libraries—so the docs can evolve with real-world experience.
