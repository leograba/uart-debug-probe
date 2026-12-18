# UART Debug Probe

Turn one Raspberry Pi Pico W (RP2040) into two independent USB serial adapters
and a management console. Plug in the running probe, open a bridge with DTR
asserted, and choose the target's baud rate. The console can stay closed.

| USB interface | Linux interface label | Pico TX | Pico RX |
| --- | --- | --- | --- |
| 00 | Probe console | — | — |
| 02 | Probe UART0 | GP0 (pin 1) | GP1 (pin 2) |
| 04 | Probe UART1 | GP8 (pin 11) | GP9 (pin 12) |

See the [Pico W pinout](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html).
Connect each TX to the other device's RX and share ground. Use 3.3 V UART
logic. Keep 5 V and RS-232 voltage levels off the GPIOs. This firmware targets
the original [Pico W](https://docs.zephyrproject.org/latest/boards/raspberrypi/rpi_pico/doc/index.html)
only. Its onboard LED is wired to the CYW43439. The probe initializes the
AIROC Wi-Fi driver for GPIO access. It does not scan for networks, join a
network or enable Bluetooth.

## Build from a fresh clone

On Ubuntu 24.04 x86-64, install the host prerequisites once.

```sh
sudo apt-get update
sudo apt-get install -y build-essential git curl ca-certificates xz-utils python3-venv
git clone --branch led-blink-2026 https://github.com/leograba/uart-debug-probe.git
cd uart-debug-probe
./probe doctor
./probe setup
./probe check
```

Setup uses the host Python 3.12+ to provision Python 3.15.3, locked tools,
Zephyr 4.5.1 and the ARM toolchain from Zephyr SDK 1.0.1 under `.probe/`.
Setup also fetches the CYW43439 firmware and regulatory data using the
hashes in Zephyr's pinned Infineon HAL. Review the
[Infineon terms](https://github.com/zephyrproject-rtos/hal_infineon/blob/eae914ed1ad0b54af28191d13da9b8e98fb5cb2b/zephyr/blobs/license.txt)
before setup. Both UF2 files embed vendor binaries.
Allow about 7 GiB for setup and build output. No global Zephyr export,
virtual environment activation or parent west workspace is required.
For the old checkout, leave its parent workspace alone and use the same commands.

## Install and use

1. Hold BOOTSEL while connecting the Pico W. Wait for the RPI-RP2 drive to mount.
2. Run `./probe devices`. Identify the physical USB path of the intended board.
3. Substitute that path below. Flashing **overwrites existing firmware**.
   See [backup and guarded validation](docs-dev/hardware.md) before unattended work.

```sh
PORT=3-3.4.1  # example only
./probe flash --port "$PORT"
./probe devices
```

The second listing shows the console, UART0 and UART1 in that order. Use your
serial terminal in raw mode with DTR enabled, normally at 115200 8N1.
Keep DTR asserted until a transaction finishes. Closing or changing settings
discards pending application data. For a write-only target, allow time for
transmission at the selected baud rate. Check `stats` for discarded bytes.
Device numbers may change on every reconnect. On the console, press Enter for
the `uart:~$` prompt and run `help` or `status`.

| Console command | Behavior |
| --- | --- |
| `status` | Show version, Git revision, image type, uptime, USB state, LED state, active links and framing |
| `stats`, `stats reset` | Show per-link counters or snapshot and clear them |
| `selftest on`, `selftest off` | Route both UARTs through the RP2040's internal loopback for host testing |
| `loopback on`, `loopback off` | Pause forwarding, test both external jumpers every five seconds and blink the LED (three short, three long) |
| `bootsel` | Enter the ROM bootloader for another flash |
| `reboot` | Restart the installed firmware |

Disconnect targets before diagnostics. With `loopback on`, the onboard LED
repeats **three short flashes and three long flashes**. This indicates that
the test is running, even if the jumper checks fail. Read the console for
each UART's result. `loopback off`, closing the console, USB suspend or a USB reset stops
the pattern. Live forwarding and `selftest` leave the LED off.

Close other terminals before using
`./probe bootsel --port "$PORT"` or `./probe test-hardware --port "$PORT"`.

## Development

| Command | Purpose |
| --- | --- |
| `./probe build` | Build the normal UF2 and SHA-256 file in `out/normal/zephyr/` |
| `./probe build --guarded` | Build the 60-second recovery variant in `out/guarded/zephyr/` |
| `./probe test` | Run pytest and native Zephyr tests without hardware |
| `./probe check` | Check formatting, lint, run tests, analyze C and verify both images |
| `./probe clean` | Delete only generated `out/` contents, preserving installed tools |
| `./probe lock` | Resolve fresh Python pins after setup. Review the diff, rerun setup and check |

The former `scripts/*.sh` and standalone serial tests have been replaced by
`./probe`. GitHub Actions runs only through **Actions → Verify Pico W → Run workflow**.
It verifies the normal UF2 checksum. To keep the embedded vendor firmware
out of shared artifacts, build the installable files locally. A push does
not start a build or release.

The illustrated [user guide](user-docs/index.html) covers wiring, terminals,
the console, the loopback LED and troubleshooting. Preview it with
`python3 -m http.server --directory user-docs`. Developer notes are in `docs-dev/`.

Read [AGENTS.md](AGENTS.md), [firmware contracts](docs-dev/architecture.md),
[hardware validation](docs-dev/hardware.md), the [modernization record](docs-dev/modernization.md)
and [LED validation](docs-dev/led-blink.md).
