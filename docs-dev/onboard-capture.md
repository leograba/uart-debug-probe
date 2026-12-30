# 4.1 bench recorder

Use the 4.1 CLI and ESP32-S3 N16R8 firmware 3.1.0. The Pico W keeps
host-side recording. The released 4.0 apps and images do not implement
these recorder commands. The USB identities remain for private bench use.

On a trusted bench, select the channel and arm capture explicitly. Tell
other users of the UART before recording. This records target RX even if
another client requests private host history. Keep power applied.

```sh
tznprobe --probe bench-s3 --uart 2 capture start
# Wait for the complete trace before stopping. A trigger freezes at the match.
tznprobe --probe bench-s3 --uart 2 capture status --json
tznprobe --probe bench-s3 --uart 2 capture stop
tznprobe --probe bench-s3 --uart 2 capture export panic.bin
tznprobe --probe bench-s3 --uart 2 capture clear
```

The trigger is a literal sequence of 1–32 UTF-8 bytes. The low-level USB
console also accepts a binary pattern as hex, e.g. `capture 2 start ff00`.
Omit the trigger for a rolling recording until stop. Match freezes on the
last matching byte. No trigger writes to a UART or drives an output.
Read the status after stopping. Export creates a new raw file on the host
with no headers, timestamps or status fields. Keep the JSON status alongside
it when interpreting a trace. A failed host write may leave a partial file.

- Each channel retains the newest 1 MiB in a separate PSRAM ring.
  `wrapped=1` means older bytes were replaced. The 1 KiB internal interrupt
  queue drains in thread context. A staging overflow or UART error freezes
  with `lost=1`. Inspect the live UART counters for hardware errors.
- The recorder follows the current UART settings. Check `status` for the
  actual baud and active `recording_mask` (bits 0–2). Opening, closing,
  purging or reconfiguring a writer can interrupt RX. `gap=1` marks a
  possible discontinuity. Pattern matching restarts across those boundaries.
- Management and export require local USB. A console close leaves capture
  running. Stop and clear explicitly before changing test subjects. Reset
  and loss of power discard all recordings. The firmware writes no recording
  to flash. Triggers and contents may be sensitive, including in host shell
  history. Exporting a full buffer takes 4096 USB requests.
- Arm refuses to replace a frozen or active recording. Stop is idempotent.
  Clear scrubs staging and the selected PSRAM buffer. Export requires a
  frozen generation and checks each reply's hex length and alphabet.
  No management command changes the active writer or starts a Wi-Fi session.

## Engineering evidence

Claude Fable 5.2 reviewed this change in two tools-disabled passes.
The first pass identified pre-trigger data loss, UART reconfiguration
and lock contention during clear. The second checked the corrections and
identified a signed hex input accepted by the CLI. A regression test now
rejects it. The S3 serial shell has a 5120-byte stack and is the only shell
backend. The Zephyr ESP startup clears external BSS. Per-capture random IDs
help detect stale reads. They provide no authentication.

At 4807d52 the linker mapped 0x300000 bytes into external BSS. Both the
guarded and normal images ran on an unwired S3 N16R8 with internal UART
loopback. The guarded image returned to ROM automatically. The initial
test exposed an idle error on UART B. Arming an otherwise idle receiver
now clears latched faults along with the old FIFO before accepting bytes.
No live owner is drained. The corrected run armed all three channels over
USB, closed management, then looped back 778 bytes per channel concurrently.
Two channels froze at 773 bytes on a literal trigger. One retained all 778
until manual stop. Each export matched the input up to its freeze point.
All three reported a possible gap during diagnostics changes and no loss.
Active replacement and export overwrite were refused. Empty exports and
clearing one channel while others were armed also passed.

Local checks passed 89 Python, 51 native Zephyr and 57 Rust tests, Clippy,
format checks, the synthetic serial client suite and both Pico firmware builds.
No external UART wiring, power interruption, or physical target was tested.

A separate 115200 baud UART C run returned all 1,049,180 input bytes live.
After wrap the frozen size was 1,048,576 bytes. The first two and last
256-byte chunks matched the expected retained tail, with wrapped=1 and
lost=0. The buffer was cleared. Both probes subsequently reported normal
live mode, no writers or monitors, and online Wi-Fi. Authenticated monitor
connections succeeded on all five channels. The S3 recording mask was zero.

## 4.1 release checks

The CLI rejects explicit baud and format options on capture and points
to armed captures when a firmware update is busy. The flag regression
failed before the fix and passed afterwards. The local release checks
passed 89 Python and 51 native Zephyr tests, Rust workspace tests,
formatting, Clippy, synthetic clients and the Pico firmware builds.
Claude Fable 5.2 reviewed the release changes once and found no material
defects. Checked the version pins, workflow conditions and guide path.

The ESP was unavailable for the release rerun. A full 1 MiB export and
wired power cycling remain unverified. A receiver error freezes capture.
Near line rate, the guide team saw USB backpressure timeouts in self-test
with capture both enabled and disabled. Use paced traffic for reproduction.
