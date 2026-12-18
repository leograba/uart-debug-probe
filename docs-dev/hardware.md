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
timed recovery on this build. It cannot recover a failure before timer
initialization or a lockup with interrupts masked.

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
