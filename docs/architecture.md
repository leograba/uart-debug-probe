# Firmware contracts

## Hardware and USB

Build for `rpi_pico/rp2040/w` only. The application overlay selects UART0
on GP0/1 through the board defaults and UART1 on GP8/9 explicitly. It creates
three full-speed CDC ACM functions with distinct interface labels. The
management shell owns the first function. Two links own the others.
Only the application initializes Zephyr's USB device stack.

USB identity defaults to the historical development pair `2e8a:0004`,
manufacturer `Graboski Tecnologia`, product `UART Debug Probe` and a serial
derived from the board's flash ID. Treat this as a local prototype identity.
No exclusive USB ID assignment has been established for this project.
Before distribution, obtain an appropriate allocation and change the defaults
in the application Kconfig and the host discovery checks together.

## Forwarding and ownership

1. The main thread initializes the links and their callbacks before enabling
   USB. The shell does not gate startup. The guarded image first arms a one-shot
   kernel timer to call the RP2040 ROM loader from the clock interrupt.
   Initialization errors and faults reaching Zephyr's fatal handler
   enter ROM in either image to avoid reboot loops.
2. USB control messages run synchronously on the USB stack thread. DTR opens
   and closes each session. A line-coding change reconfigures only that link.
   Identical settings leave queues intact. An unsupported setting stops that
   link until a valid configuration arrives. `status` shows the last applied
   configuration. `stats` counts rejected settings.
3. The CDC workqueue moves bounded chunks between the USB FIFOs and each
   link's two 2 KiB rings. A write consumes only the prefix accepted by the
   destination. When host-to-UART capacity runs out, CDC RX pauses until at
   least 64 bytes are free. A slow USB reader can still cause UART RX loss.
   No RTS/CTS wires are available. Monitor overflow and framing counters.
4. Zephyr's PL011 driver owns initialization, pin control, configuration and
   interrupt dispatch. The RP2040 bridge reads data and error bits together,
   primes the TX FIFO directly, and unmasks TX interrupts only for pending
   bytes. This avoids the synchronous callback loop in Zephyr 4.5.1's
   PL011 TX-enable path. Review this integration when changing Zephyr.
5. A single-core build assertion and short IRQ-locked transitions protect
   link ownership and the queues. Session end, mode change and USB reset
   clear application queues. The discarded counter includes bytes removed
   from both rings and host bytes drained while inactive. Bytes already
   accepted by a physical or USB FIFO may complete. There is no boot-log
   capture or replay.

Line coding accepts 300–3,000,000 baud, 5–8 data bits, none/odd/even parity
and one or two stop bits. These are configuration bounds. See the validation
record for measured rates. Counters are unsigned 32-bit values. TX counts
bytes accepted by the UART FIFO, RX counts bytes accepted by CDC, and
sessions counts DTR rising edges.

## Diagnostics

Live, internal loopback and external loopback are mutually exclusive.
Internal mode sets the RP2040 UART loopback bit while using the same
queues, CDC endpoints and interrupts as live forwarding. The host supplies
and verifies the data. Internal mode can throttle its own transmitter. It
reserves 128 bytes of return capacity for in-flight bytes and resumes as
CDC sends data to the reader. External mode takes both UARTs at 115200 8N1 and a
dedicated thread compares the exact transmitted payload on each RX with a
200 ms deadline. The console remains available during diagnostics.

Stop the active diagnostic before switching to another. Disabling it
reapplies each open link's requested settings. Console DTR loss and USB
reset also return to live mode. Never attach an external target while
running diagnostics.

## Upgrade procedure

- Update the exact Zephyr commit in the manifest and check its SDK_VERSION,
  migration notes, board defaults, driver semantics and required modules.
  Keep the import allowlist minimal. Refresh the two SDK SHA-256 values
  from the official release when changing the SDK.
- Review the Python runtime and requirements input. Run setup to fetch
  Zephyr's requirement files, then lock, inspect the lockfile diff, and
  run setup again. Keep all new tools inside the project environment.
- Update the application VERSION for a firmware release. The CLI also
  embeds the Git revision and a dirty marker for modified tracked files.
  Validate from a clean checkout and repeat guarded hardware verification.
