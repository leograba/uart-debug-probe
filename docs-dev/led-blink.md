# External loopback indicator

- [x] Recover the pattern from `led-blink` at `8bb4978`. Only external
  loopback blinks. Preserve the three short and three long pulses.
- [x] Use upstream CYW43 GPIO and provision only the required Infineon blobs.
- [x] Isolate blocking writes from forwarding and cancel on every mode exit.
- [x] Exercise timing, cancellation, errors and both images off the board.
- [x] Review the change with Claude Fable 5.2, at most twice.
- [x] Check guarded recovery before normal installation. Separate driver
  acknowledgements from visual confirmation and wired loopback evidence.

## Validation record · 2026-12-18

The 2025 branch required a private WHD hook. Firmware 1.1.0 at
`0a5a6e41e891` uses Zephyr 4.5.1's GPIO API and the board's AIROC driver.
No Zephyr patches are needed. Setup fetches only the two CYW43439 blobs
used by this target. The workflow remains manual and verifies the UF2
locally on the runner. It no longer uploads the embedded vendor binaries.

| Check | Observation |
| --- | --- |
| Local workspace and separate fresh clone | Setup succeeded, 34 pytest cases and 13 native Zephyr cases passed, byte-identical UF2 files for each variant |
| Static checks | ShellCheck, Ruff, clang-format, GCC analyzer and actionlint passed |
| Normal image | 414,396 B application flash, 136,072 B RAM |
| Guarded image | 414,388 B application flash, 136,072 B RAM |
| Recovery | Timed return to the RP2040 ROM after 60 s and explicit console BOOTSEL both worked |
| Normal image after 77 s | Configured, live, LED off, pulse count unchanged at nine and zero GPIO errors |
| Both images on the RP2040 Pico W | Three labeled USB interfaces and matching revision, 86,528 bytes per internal UART loopback with zero errors or discards |
| Both images, external diagnostics | Expected timeouts on open pins, successful GPIO writes through pattern restart, LED off after explicit stop and console DTR drop |
| Separate guarded observation | 18 pulses with no GPIO errors. Sampled cycle starts for pulses 7 and 13 were 3,384 ms apart |
| Temporary guarded build with stack analysis | 1,516 of 2,048 indicator thread stack bytes unused after 16 pulses |

The normal UF2 SHA-256 is
`b2ae3911a837c20638df3f37cf7d88a8cb7ecff75a6ca5cefa4965da1661d34f`.
Zephyr reported an empty entropy driver library at configure time. The
probe does not use credentials, TLS or secure randomness. Revisit entropy
support before adding any network use.

The native timing tests use simulated GPIO writes. Board observations
come from driver acknowledgements sampled over the console. Light emission,
wired jumper success and a separately powered USB suspend or detach were
not observed. See the [visual check](hardware.md#visual-led-check).

## Independent review

Two read-only Claude Fable 5.2 passes covered this change. The first led
to startup recovery on the normal image, external cancellation on suspend,
a 1.2 s off check longer than the longest pause, and native tests of
initialization failure and cancellation. The startup deadline preserves
Zephyr's normal network interface initialization order. Relative waits
preserve the original pulse timing with transaction overhead.

The targeted second pass found no concrete regressions. The suite captures
its pulse baseline in live mode before self-test and completed the guarded
checks in under 25 seconds of device uptime. The suspend callback runs on
the cooperative USB thread on this single-core target. Revisit the mode
check if USB callbacks move to a preemptible or multicore context.
