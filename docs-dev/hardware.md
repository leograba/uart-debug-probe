# Pico W validation and recovery

## Preparation

Use an original Pico W with a USB data cable. Consult the
[Raspberry Pi pinout and BOOTSEL guide](https://www.raspberrypi.com/documentation/microcontrollers/pico-series.html).
Disconnect all target equipment before running tests. The default test expects
GP0, GP1, GP8 and GP9 to be unconnected. It sends data and intentionally
checks for timeouts on open pins.

Use a Linux user with serial access (typically the dialout group) and a
writable desktop mount for the RPI-RP2 volume. Close all serial terminals.
Run `./probe devices` before each operation, especially after changing hubs.
The physical USB path identifies a socket. Verify which board occupies it.
The ROM identity alone cannot distinguish Pico W from non-W RP2040 models.
If desktop automount stops working, inspect `lsblk -o PATH,LABEL,MOUNTPOINT`
and the resolved sysfs path for the partition in `/sys/class/block/`.
Only mount the RPI-RP2 partition whose parent matches the selected USB path
and ROM vendor/product 2e8a:0003. Run `./probe devices` again before flashing.

If the old image matters, use [picotool](https://github.com/raspberrypi/picotool)
in BOOTSEL before flashing. Identify the bus and address with
`lsusb -d 2e8a:0003`, substitute the correct values and save privately.

```sh
umask 077
picotool save -a -v .probe/original.bin --rp2040 --bus BUS --address ADDRESS
```

Raw USB access for picotool and filesystem access to the BOOTSEL mount
are separate permissions. The flash command does not perform a backup.

## Guarded first boot

```sh
./probe check
./probe devices
PORT=3-3.4.1   # replace with the observed USB path
./probe flash --guarded --port "$PORT"
./probe devices
```

Wait at least 60 seconds and allow a few seconds for remount. Confirm that
`./probe devices` shows RP2040 BOOTSEL again on that path. This proves
timed recovery on this build. Both images have a seven-second hardware watchdog.
The guarded image goes directly to ROM after a watchdog timeout.
The normal image retries once before falling back to ROM.
Automatic recovery can still fail. If the device stops responding,
unplug the Pico, hold BOOTSEL, reconnect the same port and release the
button. Verify the ROM identity again before any further write.

For a watchdog regression check, verify a fresh UF2 upload reaches the
guarded console and remains there for more than seven seconds. Then
verify the full timed return. To test expiry on an attended bench, use a
temporary guarded build that skips `wdt_feed` after nine seconds of uptime.
Expect the console to appear and BOOTSEL to return around 15–16 seconds
after boot. Keep interrupts and the 60-second fallback running. Remove
the temporary change and rebuild both images before continuing.

```sh
./probe flash --guarded --port "$PORT"
./probe test-hardware --port "$PORT"
./probe bootsel --port "$PORT"
./probe flash --port "$PORT"
./probe test-hardware --port "$PORT"
```

The guarded sequence must finish within its one-minute window. The normal
image cancels the recovery timer once USB starts. Verify `image=normal` and `mode=live`
in the console after the final test. The helper holds console DTR until the
ROM is detected because the shell can otherwise stall while echoing input.

The host validates checksums, target and variant metadata, every UF2 block
and the actual block device behind the mount. It then waits for the three
interface labels under the same USB path and checks the running revision
and image type over the console. If discovery fails, inspect
`./probe devices`, the mount and access rights. Never try random ACM ports.
If the running shell cannot return to ROM, unplug the board, hold BOOTSEL,
reconnect USB, then release the button.

## Interpreting results

- Native tests cover transport and LED timing with simulated hardware. Host tests use
  synthetic files and mocked devices.
- The default hardware suite opens both bridges before the console,
  checks configuration changes, transfers distinct binary data concurrently
  using internal UART loopback, exercises DTR and verifies counters.
  Each port returns 86,528 bytes including a 64 KiB full-duplex transfer
  and a 16 KiB transfer with the reader deliberately delayed by 1.6 s.
  It then expects a timeout on each unwired external loopback and restores
  live mode. It checks successful CYW43 writes through a pattern restart,
  explicit cancellation and console DTR loss. The suite resets UART
  counters and changes port settings.
- For the physical test, fit **GP0 ↔ GP1** and **GP8 ↔ GP9** jumpers with
  the board unplugged. Reconnect normally, confirm the USB path, then run
  `./probe test-hardware --wired --port "$PORT"`. This requires successful
  external diagnostic exchanges and transparent live bridge echoes.
  Remove jumpers before attaching targets.

## Visual LED check

With the target equipment disconnected, open the probe console with DTR
asserted. Check that the LED is dark in live mode and during `selftest on`.
Run `selftest off`, then `loopback on`. Watch for three short flashes and
three longer flashes followed by a pause. Let it repeat at least once.
Run `loopback off` during a long flash and check that the light goes out.
Repeat with a console close instead of the off command. Reopen the console
and check for `mode=live`, `led=off`, `errors=0` and `rc=0` in `status`.

## Wireless validation

Keep the target pins disconnected. Before either suite, close all writer
and monitor sessions and turn off optional patterns with `wifi led-off`.
Do not run diagnostics on production targets. Treat flash backups from a
paired board as secrets. Never restore a paired flash snapshot verbatim.
It contains the boot seed and restoring it may repeat random values.
Exclude the storage partition from restores and pair with fresh secrets.

1. Verify guarded recovery and normal USB operation as above. For a new
   board, follow [pairing](../user-docs/wireless.html#pair). Keep the
   existing keys if the board is already paired.
2. Check `wifi status` on USB for a DHCP address. Resolve the reported
   hostname with `getent ahostsv4 NAME.local`. Close the console.
3. Run `./probe test-wireless --port "$PORT"`. It uses the device-reported
   address, clears UART counters and starts internal loopback. Expect
   two concurrent 64 KiB transfers, busy USB exclusion, baud changes,
   both monitor copies, rejection of monitor input, forced revocation
   and independent wired USB and wireless host connections. The suite
   exits internal mode. An external UART peer is unnecessary.
4. For a browser check, keep the USB console open after `selftest on`.
   Start `./probe terminal --host NAME.local`, type a short phrase,
   verify the echo, disconnect and reconnect. Exit the terminal, run
   `selftest off` and verify `mode=live` and free owners in `sessions`.
5. Request `wifi reconnect` with a USB loopback transfer running. Check
   that USB data continues, the station rejoins and fresh clients can
   connect. A power-only setup needs a separate test with the data cable
   removed. Confirm power before unplugging an unattended device.

## Momentary controls in firmware 2.2

Keep GP2, GP3, GP10 and GP11 disconnected for bench validation as well
as the UART pins. Test pulse commands in live mode with the target absent.
The two outputs per UART model reset and power *button* inputs. The firmware
takes each line low and switches back to input with pulls disabled on timer
expiry. It never commands high. The nominal low times are 100 ms and 250 ms
respectively. One reservation spans both callers, all lines and a two-second
cooldown. It excludes flash writes and entry to diagnostics. A positive
acknowledgement means started. Never automatically retry a missing reply.

| UART | Reset | Power button |
| --- | --- | --- |
| A / 0 | GP2, pin 4 | GP3, pin 5 |
| B / 1 | GP10, pin 14 | GP11, pin 15 |

The release timer survives host loss. It depends on interrupts and a working
kernel. The fatal path releases the lines before ROM recovery. Both builds use a
hardware watchdog, which is slower than the nominal pulse. Software cannot guarantee a
maximum low time during a hardware or kernel lockup. Use an independently
limited, isolated, fail-safe fixture. Do not drive loads or wire directly to
unverified inputs. Check reset, BOOTSEL, probe power loss, weak pull-ups,
back-feed, line voltage and timing on the fixture before connecting a target.
Pads may have pulls active before early boot and in ROM. Disconnect all
targets before updating. No electrical or external reset behavior has been
qualified. Native tests substitute GPIO state and use real Zephyr timers.

### 2.2 design review and offline qualification

One Claude Fable 5.2 pass found a startup typo and risks around pulls,
reset, flash stalls, unauthenticated eviction and RAM. Startup releases
the pins in PRE_KERNEL_1. Pairing load and seed advance precede USB and
the wireless worker. Control admission waits for the previous connection
to finish or expire. The driver uses 11 TLS contexts, 10 credentials,
16 network contexts, 18 connections, 32 file descriptors and a 52 KiB
TLS heap. Guarded linking left about 6 KiB free. The control record
is cleared from RAM on a binding mismatch. Staging rejects an existing
key destination and preserves pending material on uncertain outcomes.
Offline checks passed 66 Python tests and 19 native Zephyr tests, including
the four-line GPIO simulation. Verify concurrent sessions on real hardware.

### 2.2 stress incident and recovery changes

On isolated RP2040 Pico W hardware, candidate `365867d` entered guarded
mode, remained online past 15 seconds and returned to ROM at the timed
deadline. Normal firmware retained the old profile. All four TLS roles
authenticated and the control port remained unavailable. Dual USB internal
loopback matched 512, 65536 and 4096 bytes per link at the requested
rates. During the next phase with delayed host reads, the cleanup request
to disable self-test received no response. The host still enumerated all
three CDC interfaces. Status, BOOTSEL and reboot received no confirmation.
No pairing write or pulse occurred. The earlier radio-only issue left USB
usable. There is no evidence establishing the same root cause here.

Claude Fable 5.2 pass two of two reviewed the recovery design. Verified
that the Pico SDK release path uses SIO direction writes and the indicator
path only signals the worker. Mask inactive UART interrupts and disable
unproductive CDC interrupts. Both images now require progress from the
system workqueue and a low-priority thread, with a 20-second grace period
before the hardware watchdog is left to expire. This detects starvation
even if an interrupt or a busy workqueue is still running. The existing
fatal fault handler continues to enter ROM. Intentional reset paths clear
the watchdog marker. The watchdog cannot detect every individual endpoint
stall and does not identify its cause. The revised build passed 66 Python
tests and 21 native Zephyr tests. Repeat guarded recovery and the delayed
read test before approving normal firmware. Preserve the old profile until
all legacy roles are verified after the upgrade.

### Firmware 2.2.0 qualification at b6fe279

The isolated RP2040 Pico W returned to BOOTSEL on schedule after physical
recovery and a guarded flash. A second guarded boot passed the dual UART
test, LED pattern restart and ROM return. The normal build retained all
four existing TLS roles. Wireless control was unavailable until re-pairing.

On two normal runs each UART matched 86,528 bytes with no errors or
discards, including the delayed reads. The subsequent LED checks failed.
The USB console remained responsive, the chip reported LED I/O errors and
a wireless connection timed out despite an assigned address. This resembles
the [known radio issue](wireless.md#open-hardware-issue). After a console
restart the full test passed, including seven LED pulses and authenticated
connections. Boot timing varied. The cause is unresolved. The watchdog
change has not been proven to prevent the earlier USB hang.

One full USB re-pair rotated all keys. Both private host profiles migrated.
All five TLS roles authenticated. The CLI reported successful starts for
USB reset on A, USB power button on B, wireless power button on A and
wireless reset on B. Both writers and monitors stayed connected across
a fifth authenticated control request. No external target was attached.
These checks establish protocol acceptance only. Voltage, pulse width,
external reset and power button behavior still require a wired fixture.

Before and after pairing, wireless internal loopback matched 65,536 bytes
per UART. Both monitors matched their writers. Monitor input was rejected
and mixed USB and Wi-Fi writers passed. USB and Wi-Fi client suites passed.
Two earlier Wi-Fi runs failed at the piped terminal immediately after
terminating the prior writer. The unchanged suite passed on a subsequent
run and again after pairing. Immediate reopen reliability remains uncertain.

## Target control in firmware 2.3.0

On 2026-12-22 an unwired RP2040 Pico W ran guarded and normal images from
`5f74987e15d1`. The guarded image returned to ROM. Delayed USB reads matched
86,528 bytes per UART. Two mixed USB and Wi-Fi runs passed without framing
errors or overflows. The Linux client suite passed on each transport using
internal loopback. Network provisioning over USB preserved all five keys.

Temporary fixture records exercised both channels over USB and Wi-Fi,
including wireless authorization, hold expiry and cancellation, cold boot,
reset with a strap and the maintenance interlock. An exclusive USB worker
blocked a competing wireless request on its channel while the other channel
remained available. After revocation and shutdown we removed both records.
The final check found both UARTs idle, no extended fixture configuration
and all five authenticated endpoints reachable. No external relay, voltage,
target boot, image deployment or recovery result was measured.

The [rehearsal](https://github.com/leograba/uart-debug-probe/actions/runs/51047798215)
and [v3.8.0 release](https://github.com/leograba/uart-debug-probe/actions/runs/51050146944)
used the same commit. All 13 asset attestations verified. Checksums passed
and the public UF2 matched the normal bench image byte for byte. The
downloaded Linux x86-64 GUI read the installed version and checked for
updates. The CLI downloaded the same image and passed online and offline
flash dry runs. Synthetic client, control, lab and assistant checks passed
with the published CLI. All 19 [deployed guide](https://github.com/leograba/uart-debug-probe/actions/runs/51052225634)
pages matched the release render.
