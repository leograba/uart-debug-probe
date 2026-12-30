# Firmware contracts

## Hardware and USB

For the three-channel board see [ESP32-S3](esp32s3.md).
The following wiring applies to `rpi_pico/rp2040/w`. The application overlay selects UART0
on GP0/1 through the board defaults and UART1 on GP8/9 explicitly. It creates
three full-speed CDC ACM functions with distinct interface labels. The
management shell owns the first function. Two links own the others.
Only the application initializes Zephyr's USB device stack.

USB identity defaults to the historical development pair `2e8a:0004`,
manufacturer `Graboski Tecnologia`, product `tznprobe` (previously `UART Debug Probe`) and a serial
derived from the board's flash ID. Treat this as a local prototype identity.
No exclusive USB ID assignment has been established for this project.
The 3.1 release retains this prototype pair for compatibility. This risks
collisions with other products. For an allocated pair change application
Kconfig, the OS adapters and all discovery checks together. See
[firmware distribution](firmware-management.md).

## Forwarding and ownership

1. The main thread initializes the links and their callbacks before enabling
   USB. Pairing storage and boot seed rotation run before USB
   accepts data. Network association runs on a separate worker.
   The shell and network connection do not gate USB startup. Both images arm a one-shot
   timer at POST_KERNEL priority 0, before AIROC device initialization.
   The clock interrupt calls the RP2040 ROM loader after 60 seconds.
   Normal firmware cancels this timer after successful USB startup.
   Both images arm a seven-second hardware watchdog and feed it once
   per second from the timer. A low-priority thread submits a progress
   check to the system workqueue, which runs the CDC ACM callbacks.
   Twenty consecutive missed checks stop feeding until hardware reset.
   A stalled kernel clock prevents feeding immediately. A failure
   confined to a shell, endpoint or radio can escape this check. The ROM
   uses watchdog reset after upload too. Scratch register 1 distinguishes
   an armed timeout from a deliberate reset. Guarded timeouts return to
   ROM. Normal firmware retries startup once, then enters ROM on another
   timeout before 300 consecutive successful checks. Check `watchdog_recovered` in
   `status` after reconnect. Intentional resets clear the marker.
   Initialization errors and faults reaching Zephyr's fatal handler
   enter ROM in either image to avoid reboot loops.
2. USB control messages run synchronously on the USB stack thread. DTR opens
   and closes each USB session on a free link. A line-coding change reconfigures only that link.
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
   link ownership and the queues. Session end and mode changes
   clear the affected application queues. A USB reset ends USB sessions
   and diagnostics while live wireless writers keep their queues. The discarded counter includes bytes removed
   from both rings and host bytes drained while inactive. Bytes already
   accepted by a physical or USB FIFO may complete. There is no boot-log
   capture or replay.

Line coding accepts 300–3,000,000 baud, 5–8 data bits, none/odd/even parity
and one or two stop bits. These are configuration bounds. See the validation
record for measured rates. Counters are unsigned 32-bit values. TX counts
bytes accepted by the UART FIFO, RX counts
bytes passed to CDC or staged for a wireless writer, and sessions counts
USB starts and new wireless writer claims. Neither counter confirms
delivery to the application.

## Wireless sessions

The [wireless validation record](wireless.md) covers the security boundary
and tests. The USB shell alone manages the station and diagnostic mode.
The network worker owns DHCP progress, socket lifetime and the active
profile. Each UART grants one writer and one passive copy of incoming
data. A denied USB open stays denied until DTR falls. USB writes while
denied are counted as discarded. Monitor settings are virtual. A monitor
can listen alone at the last applied settings. A 1 KiB monitor queue
per UART isolates slow readers. Check `sessions` for monitor losses.

The worker visits four nonblocking TLS listeners and clients in a fixed
order with a 2 ms sleep between rounds. Each connection owns its parser,
256-byte input and 512-byte output. A full UART queue retains the input
offset and Telnet escape state. The worker retries blocked TLS sends
with the same buffer. The negotiation deadline is four seconds. Pending
output has a ten-second deadline. TCP keepalive uses a 15-second idle
period, five-second interval and three probes. A missing address or
network disconnect revokes all remote claims before retry.

A separate thread checks local radio command responses at 15-second
intervals while paired and enabled. A failed access point join alone
does not count. Three consecutive controller errors override the
reported association state with `wifi=stalled`. In normal firmware
without a USB host since startup, this allows one restart. Watchdog
scratch register 2 records the attempt across warm resets. Twenty
successful checks in a row rearm recovery. A configured USB host at
any time in this boot suppresses automatic restart. Guarded builds
never restart in response to these checks.

A writer excludes entry into diagnostics. Opening a writer after starting
`selftest` permits an internal wireless test. Exiting that mode revokes
the writer before restoring live pins. External diagnostic mode excludes
all remote sessions. Switching modes drops monitors.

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

## External loopback indicator

The `led0` alias maps to active-high WL_GPIO0 on the CYW43439. GP25 is
the SPI chip select. Zephyr's [Pico W LED sample](https://docs.zephyrproject.org/latest/samples/boards/raspberrypi/pico_w_wifi_led/README.html)
shows the upstream GPIO path. The board selects CYW43439, extra heap for the AIROC driver. The application uses a 6 KiB main stack. The network shell is disabled.
The USB command `wifi led-on` enables additional status pulses until
reboot. The [Wi-Fi guide](../user-docs/wireless.html#led) describes them.
External diagnostics always override the network light.

GP24 alternates between PIO SPI data and the active-low radio wake signal.
Zephyr masks its edge interrupt during transfers. The probe samples GP24
only in GPIO mode every 100 ms. Two low samples in a row prompt another
notification to the WHD worker. No SPI transaction happens in the timer
callback. The `wakes` field counts extra notifications, which may also
occur during normal traffic. Recheck the polarity, pin sharing and WHD
internals on every upgrade. This build selects
WHD's worldwide XX country setting. Check the appropriate radio
configuration for the intended deployment.

USB suspend ends external diagnostics while preserving configuration for
resume. The bridge notifies the indicator thread on external mode transitions.
A binary semaphore interrupts any pulse or pause. The latest requested
state wins, including a quick off/on, which restarts the sequence.
Only the indicator thread makes blocking GPIO calls. A write already in
progress can finish after cancellation. The worker then sets the output
inactive before applying the latest requested pattern. After an error it tries to restore the off state and backs off
for a second before retrying.

Each short pulse lasts 120 ms with 120 ms off. Each long pulse lasts
350 ms with 300 ms off. After the third long pulse, add 600 ms off.
One nominal cycle takes 3.27 s plus GPIO latency and scheduler rounding.
It runs independently of the five-second UART diagnostic interval.

In `status`, `led` is the last successful output or `unknown` while
initializing or after a failure. `rc` is the most recent GPIO result.
`pulses` counts successful on writes and `errors` counts failed operations
since boot. Both are unsigned 32-bit counters independent of `stats reset`.
The [upstream driver](https://github.com/zephyrproject-rtos/zephyr/blob/v4.5.1/drivers/gpio/gpio_cyw43.c)
caches its output, so reading that value cannot confirm light emission.

## Upgrade procedure

- Update the exact Zephyr commit in the manifest and check its SDK_VERSION,
  migration notes, board defaults, driver semantics and required modules.
  Keep the import allowlist minimal. Refresh the two SDK SHA-256 values
  from the official release when changing the SDK.
- Review the Python runtime and requirements input. Run setup to fetch
  Zephyr's requirement files, then lock, inspect the lockfile diff, and
  run setup again. Keep all new tools inside the project environment.
- Update the application VERSION for a firmware release. The CLI also
  embeds the Git revision and a dirty marker for changes under app, dev or west.yml.
  Validate from a clean checkout and repeat guarded hardware verification.

For firmware 2.3 see [target control](target-control.md) for the shared
control protocol, fixture leases and maintenance interlocks.
