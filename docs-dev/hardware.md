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
timed recovery on this build. Guarded images also have a seven-second
hardware watchdog fallback for a stopped system clock after arming.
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
kernel. The fatal path releases the lines before ROM recovery. Only guarded
builds have the additional recovery watchdog. Software cannot guarantee a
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
