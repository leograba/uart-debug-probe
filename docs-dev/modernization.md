# Modernization checklist

Target a single RP2040 Pico W with independent live UART sessions. Preserve
the shell and external diagnostic commands. Keep the board in BOOTSEL until
all off-device checks and both images are ready.

- [x] Inspect the baseline, USB identity, unrelated serial ports and disk space.
- [x] Review important changes with Claude Fable 5.2, at most two passes per change.
- [x] Isolate and pin Zephyr, the ARM SDK and host dependencies.
- [x] Rebuild the bridge, session control, diagnostics and ROM recovery.
- [x] Check failure paths in native and host tests. Build both image variants.
- [x] Validate timed and explicit recovery, then test the final image.
- [x] Verify the quick start, local checks and manual CI definition.

## Validation record · 2026-12-18

Firmware 1.0.0, source revision `110fa1b1605b`, Ubuntu 24.04 x86-64.
Both the incremental workspace and a clean build in a separate clone passed
`./probe check`. Both produced byte-identical images for each variant.

| Evidence | Observed result |
| --- | --- |
| Host and native | 27 pytest cases and 8 Zephyr native_sim cases passed |
| Static checks | Ruff, ShellCheck, Zephyr clang-format style, GCC analyzer, actionlint passed |
| Original generic Pico build | 91,176 B application flash, 32,952 B RAM |
| Normal Pico W build | 72,724 B application flash, 40,480 B RAM |
| Guarded Pico W build | 72,824 B application flash, 40,536 B RAM |
| Pico W, both variants | Revision and image type confirmed over three labeled CDC interfaces |
| Internal UART loopback | 86,528 bytes per link per variant, no mismatches, discards, overflows, framing errors or rejected settings |
| Recovery during development | Timed ROM return, explicit BOOTSEL, software reboot and reflashing observed |
| External diagnostics | Both unwired UARTs timed out as expected and returned to live mode |

The flash figures exclude the unchanged 256-byte second stage. Larger
per-link queues increase RAM use. The normal UF2 SHA-256 is
`892bb2d543bc3fe4bf747d70217055e233ee860632eade507523894cd1f084fb`.

Tests exercised 9600, 38400, 115200 and 230400 baud data, independent
DTR, live 57600 baud and 7E2 configuration, repeated opens and diagnostic
exclusion. The initial delayed-reader test overflowed. Throttling the
internal sender fixed this and the case is in the hardware suite.
A separate early-close check at 9600 baud observed 63 bytes accepted by
the UART and 705 counted as discarded out of 768. Rejection of 110 baud
and recovery at 115200 were also observed.

## Independent review

Two read-only Claude Fable 5.2 passes covered firmware and host changes.
The first identified silent truncation, fatal recovery gaps, incomplete
flash verification, diagnostic exit reporting and missing package hashes.
Retained live session boundaries and added discard accounting. Added ROM
recovery, running-image verification, error handling and lockfile hashes.
The second pass reported no new blockers. Follow-up checks covered the
counter reset and failed configuration cases. Both images enter ROM on
fatal errors handled by Zephyr. No additional reviewer rounds were used.

## Limits

- No external jumpers or target devices were attached. Pin-level echo and
  actual wire timing remain unverified. No fatal faults were injected.
- The original firmware could not be backed up through picotool because
  the host denied raw USB access.
- Clean configuration emits the upstream Pico W CYW43439 choice warning
  with networking disabled. Neither wireless stack is used.
- The manual GitHub workflow was linted and its commands exercised locally.
  No hosted run was dispatched.
