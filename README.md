# tznprobe

Use one USB cable or Wi-Fi to open independent target consoles, capture
boot logs and control a wired test fixture. Each UART can have a writer
and a read-only observer. The management console stays separate.

tznprobe 4.0 supports two targets on the original RP2040 Pico W and three
on the [ESP32-S3 N16R8](docs-dev/esp32s3.md) through native USB.

**Private bench evaluation only.** Both firmware images use non-unique USB IDs.
Use only on your own test boards. Do not manufacture, sell or redistribute
devices with this firmware installed.

The Rust workspace builds the **tznprobe** CLI and **tznprobe-gui** desktop
app for Linux, macOS and Windows. They share profiles, virtual serial ports
and a local RFC 2217 endpoint tested with labgrid, pySerial, Miniterm and
gensio. See [host development and release checks](docs-dev/tznprobe.md).
With an isolated fixture, [target control](https://leograba.github.io/uart-debug-probe/control.html) adds supply switching, buttons and recovery recipes. See the [engineering contract](docs-dev/target-control.md) for worker access and test limits.
The Linux-only `./probe` and browser terminal below are developer tools.

Read the illustrated [user guide](https://leograba.github.io/uart-debug-probe/)
for wiring, terminals, Wi-Fi and troubleshooting.

## Pico W wiring

| USB interface | Linux interface label | Pico TX | Pico RX |
| --- | --- | --- | --- |
| 00 | Probe console | — | — |
| 02 | Probe UART0 | GP0 (pin 1) | GP1 (pin 2) |
| 04 | Probe UART1 | GP8 (pin 11) | GP9 (pin 12) |

See the [Pico W pinout](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html).
Connect each TX to the other device's RX and share ground. Use 3.3 V UART
logic. Keep 5 V and RS-232 voltage levels off the GPIOs. The UF2 targets
the original [Pico W](https://docs.zephyrproject.org/latest/boards/raspberrypi/rpi_pico/doc/index.html)
only. Its onboard LED is wired to the CYW43439. The probe initializes the
AIROC driver for GPIO access. Wi-Fi joins only after USB pairing.
Bluetooth stays off.

## Install release firmware

Download the [latest release](https://github.com/leograba/uart-debug-probe/releases/latest)
for Pico W (UF2) or ESP32-S3 N16R8 (BIN). Review the firmware notices. Disconnect
targets and use **Firmware** in the desktop app or run
`tznprobe firmware recovery` for offline instructions. On a running
probe use `tznprobe fw check` and `tznprobe fw flash` over USB. See
[setup and recovery](user-docs/get-started.html) for details.

## Build firmware from a fresh clone

On Ubuntu 24.04 x86-64, install the host prerequisites once.

```sh
sudo apt-get update
sudo apt-get install -y build-essential git curl ca-certificates xz-utils python3-venv
git clone https://github.com/leograba/uart-debug-probe.git
cd uart-debug-probe
./probe doctor
./probe setup
./probe check
```

Setup uses the host Python 3.12+ to provision Python 3.15.3, locked tools,
Zephyr 4.5.1 and the ARM toolchain from Zephyr SDK 1.0.1 under `.probe/`.
Setup verifies the pinned xterm.js browser assets and fetches the CYW43439 firmware and regulatory data using the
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
| `wifi status`, `wifi reconnect` | Show network state and address or request a fresh connection |
| `wifi disable`, `wifi enable` | Stop or resume networking for this boot |
| `wifi forget` | Erase saved pairing while disabled and idle. Reboot afterwards |
| `wifi led-on`, `wifi led-off` | Enable or disable network patterns until reboot |
| `sessions`, `sessions close 0` | Show both owners and monitors or drop UART0 wireless sessions. Use 1 for UART1 |
| `bootsel` | Enter the ROM bootloader for another flash |
| `reboot` | Restart the installed firmware |

Disconnect targets before diagnostics. With `loopback on`, the onboard LED
repeats **three short flashes and three long flashes**. This indicates that
the test is running, even if the jumper checks fail. Read the console for
each UART's result. `loopback off`, closing the console, USB suspend or a USB reset stops
the pattern. By default live forwarding and `selftest` leave the LED off.

Close other terminals before using
`./probe bootsel --port "$PORT"` or `./probe test-hardware --port "$PORT"`.

## Wireless development

**Known hardware issue.** Heavy dual USB traffic can stall Wi-Fi and the
onboard LED while USB keeps working. Check `wifi status` on the USB console.
If it reports `wifi=stalled`, save your work and use `reboot` on the console.
This interrupts both UARTs. Keep BOOTSEL accessible and see the
[test record](docs-dev/wireless.md) for recovery behavior and limits.

USB works out of the box. Wi-Fi is optional. Install the normal image first.
Pair on a trusted computer over USB for a private 2.4 GHz WPA2 Personal LAN.
Close the USB ports, remote sessions and diagnostics before pairing.

```sh
./probe pair --port "$PORT"
# Enter the network name and passphrase when prompted. Use the reported name or IP.
HOST=probe-example.local
./probe terminal --host "$HOST" --uart 0
```

Pair once. The Wi-Fi profile survives reboot and normal firmware updates.
On Linux with NetworkManager, add `--current wlan0` to `pair` to transfer
the active interface's saved credentials. Substitute your actual interface.
`wifi status` on the console shows connection progress, IPv4 and mDNS name.
Once configured, the probe can start Wi-Fi on power alone.

The browser terminal runs on the client computer. Only that computer needs
the CLI and keys. There is no gateway beside the probe. Use `--monitor` to
see target output without taking control. To use an existing pySerial app,
leave this running and open `rfc2217://127.0.0.1:7001` in the app.

```sh
./probe tunnel --host "$HOST" --uart 1 --local 7001
```

Each UART admits one USB or wireless writer and a separate read-only
monitor. A busy USB open must close and reopen after the writer leaves.
Allow time for transmission before closing or changing settings.
Remote traffic uses RFC 2217 over authenticated TLS. The local tunnel
trusts programs on your computer. Keep the browser link private and
never forward the ports to the internet.

Protect all endpoint keys in `.probe/private/` and the board itself. Anyone
with flash access could read the Wi-Fi profile and keys. Back up the
keys securely before deleting the workspace. See the [Wi-Fi guide](user-docs/wireless.html)
for role-specific keys, different computers, rotation and recovery.

## Development

| Command | Purpose |
| --- | --- |
| `./probe build` | Build the normal UF2 and SHA-256 file in `out/normal/zephyr/` |
| `./probe build --guarded` | Build the 60-second recovery variant in `out/guarded/zephyr/` |
| `./probe test` | Run pytest and native Zephyr tests without hardware |
| `./probe check` | Check formatting, lint, run tests, analyze C and verify both images |
| `./probe test-wireless --port "$PORT"` | Exercise paired wireless and mixed USB sessions with targets disconnected |
| `./probe clean` | Delete only generated `out/` contents, preserving installed tools |
| `./probe lock` | Resolve fresh Python pins after setup. Review the diff, rerun setup and check |

Run **Actions → Verify Pico W** for a firmware-only check. The **tznprobe release**
workflow also verifies firmware and runs native host builds. Manual runs
rehearse packaging. Only a qualifying version tag on main history can
publish the host archives and normal Pico W UF2, its metadata and notices.
The guarded image stays in the build workspace.

The [user guide](https://leograba.github.io/uart-debug-probe/) is published from
[`user-docs/`](user-docs/README.md) on `main`, with the downloads of the latest
stable release. A push to `main` that changes the guide republishes it, and so does a
release. Pages regenerates illustrations and download links. Preview source pages with
`python3 -m http.server --directory user-docs`. Developer notes are in `docs-dev/`.

Read [AGENTS.md](AGENTS.md), [firmware contracts](docs-dev/architecture.md),
[hardware validation](docs-dev/hardware.md), the [modernization record](docs-dev/modernization.md),
[LED validation](docs-dev/led-blink.md) and [wireless validation](docs-dev/wireless.md).
