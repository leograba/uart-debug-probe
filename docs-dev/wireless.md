# tznprobe wireless firmware 2.2

## Decisions

The device speaks RFC 2217 inside authenticated TLS. No raw serial listener
or network management shell is enabled. The Pico joins as an IPv4 station
on a provisioned WPA2 Personal network. Connection setup and retries run
independently of USB. DHCP has a 30-second deadline. The worker waits ten
seconds between failed attempts. The USB shell shows the unique mDNS host
name and IPv4 address. Discovery is by hostname, without a service browser.

| Role | TLS port | Key file |
| --- | --- | --- |
| UART0 writer | 4000 | `uart0.key` |
| UART1 writer | 4001 | `uart1.key` |
| UART0 observer | 4100 | `monitor0.key` |
| UART1 observer | 4101 | `monitor1.key` |
| Optional pulse control | 4200 | `control.key` |

Control is independent of RFC 2217. One authenticated connection accepts
the three ASCII bytes `TP1` and one binary line index (0 to 3) in the order
A reset, A button, B reset, B button. One response byte indicates accepted
(0) or busy (1). The server closes after this reply or after four seconds.
No credential grants multiple roles. Do not share the control key with
observers. See [hardware limits](hardware.md#momentary-controls-in-firmware-22).

A legacy pairing leaves port 4200 closed. The host sees `pair=2` in status
and uses `pair2` with a fresh set of keys, the standard 274 bytes plus
32 bytes of control key before the CRC. The extra NVS record stores the
key and SHA-256 of all four UART keys. The original record and its boot
seed format remain unchanged. A partial update can disable control. Only
a matching set can enable it. Reboot to apply any pairing. The original
`pair` command invalidates the extension. Keep pending files on failure.

The client computer supplies TLS for existing RFC 2217 applications. The
browser companion serves pinned xterm.js assets on loopback, checks Host,
Origin and a private URL token, then opens a single-use local pySerial
relay. No browser credentials are sent to the board. The standalone
`tunnel` command stays available to **all local users** until stopped.
Use a trusted client machine. All listeners on the board require a distinct
32-byte PSK per role and UART. The host caps TLS writes at 1 KiB to fit
the 2 KiB device record limit. The local relay requires Telnet negotiation
to start. Browser text is UTF-8. Use pySerial for arbitrary binary writes.

The [RFC 2217](https://www.rfc-editor.org/rfc/rfc2217) implementation
targets pySerial. It requires bidirectional BINARY and COM-PORT-OPTION,
escapes IAC, negotiates framing, accepts purge and suspend/resume, and
returns effective line settings. Only TX and RX are routed. RTS and DTR
are virtual. Physical break, modem signals, flow control and asynchronous
line state reports are unsupported. A monitor echoes its client's initial
settings without applying them. Query the actual settings via `sessions`.
See [firmware contracts](architecture.md) for queue and ownership rules.

## Pairing and trust

Use [USB pairing](../user-docs/wireless.html#pair) with a verified board.
The physical USB console is trusted. The helper generates the keys and an
independent 48-byte boot seed from OS randomness. The versioned record in
`pairing.h` and `dev/wireless.py` is a USB and storage ABI. A CRC detects
transfer errors. The shell bypass handles the secret frame without history
or echo. The host activates staged keys only after device confirmation.
An uncertain outcome leaves private `*.key.new` files for recovery. Retry
with a new key directory. Never attach these files or a USB trace to a bug.

The last 16 KiB of flash hold a CRC-protected NVS partition. Pairing and
erasure reserve both UARTs to avoid flash writes while forwarding. The
normal image rotates and commits the next seed on boot before enabling
TLS. The guarded image does the same. Both use HMAC-DRBG with SHA-256
from the pinned TF-PSA-Crypto module. Revisit its private header on upgrades.
The application supplies the entropy driver. Zephyr's empty drivers/entropy
library warning is expected. The TLS date warning concerns X.509 validation.
This configuration uses TLS 1.2 PSK-AES128-GCM-SHA256 without certificates.

Treat these as lab credentials. Physical access or a flash dump exposes
the Wi-Fi credentials, PSKs and seed. This PSK suite has no forward secrecy.
Protect backups and never duplicate or roll back the seed. Close sessions,
disable Wi-Fi and use `wifi forget` followed by a reboot to decommission.
A firmware update alone preserves the profile. Keep the device on a trusted
network. Resource exhaustion or radio interference can disrupt service.

## Bounded review

Two passes with Claude Fable 5.2, tools disabled. The initial pass led to
monitor-only RX, virtual monitor settings, release of denied USB opens,
short pre-negotiation timeouts, eviction of unauthenticated contenders,
boot-time flash ordering and bounded host records. Closing a port or
changing its line keeps the existing discard contract. Clients must await
completion before either operation.

The second pass prompted staged keys, an initial IAC check and a single-use
browser relay. Confirmed keepalive in the generated configuration and gated
flash updates on monitor inactivity. The firmware already rejects data
before negotiation. No third review was requested.

## Validation record

Hardware observations below apply to the RP2040 Pico W with GP0, GP1,
GP8 and GP9 disconnected. Internal PL011 loopback exercises both UARTs,
interrupts and real transports. It does not establish external signal
quality or sustained throughput from an unthrottled target.

- [x] Paired over USB on an authorized WPA2 network. Observed DHCP,
  local name resolution and pairing persistence through updates. Earlier
  normal image `7487e37` reported nine hours of uptime with Wi-Fi reachable.
  This was an idle observation. Browser input, echo and reconnect worked
  in headless Chrome against this firmware.
- [x] On guarded `8334fd9`, both wireless writers echoed 65,536 bytes
  apiece concurrently at 115200 baud in about 7.3 seconds. Both monitor
  copies matched at 57600 and 115200 with four concurrent TLS sessions.
  A rejected USB write accounted for six discarded bytes. Monitor input
  disconnected only the monitor. Forced handoff and concurrent USB UART0
  and wireless UART1 passed. USB echoed 3,584 bytes across a requested
  Wi-Fi reconnect that took 3.17 seconds. These were separate exercises.
- [x] Guarded `bd1205f` passed both the USB and wireless suites on one
  boot. Timed and console-directed BOOTSEL return were observed.
  USB tests returned 86,528 bytes per port without overflow or framing
  errors. LED writes succeeded through a pattern restart on passing runs.
- [x] At `a1cce0bce1ec`, two checkouts produced identical normal and
  guarded UF2 images. Both passed `./probe check` with 54 host tests,
  18 native cases and six pySerial deprecation warnings. Normal RAM use
  was 253,648 of 270,336 bytes. The final single-use browser relay also
  passed Chrome against the native C echo adapter over TLS. The health
  threshold, exclusion and restart budget have native tests.
- [x] Fixed a false watchdog trip on UF2 upload. The first guarded
  `a1cce0bce1ec` upload returned immediately to ROM. With the reset
  marker, a temporary build that stopped feeding the watchdog at nine
  seconds reached the console and then entered ROM at about 16 seconds.
  The delivered build feeds the watchdog continuously.
- [x] At `ce3c583f87b6`, both checkouts again passed 54 host tests and
  18 native cases and produced identical images. Guarded firmware
  returned to BOOTSEL both on command and at the 60-second timeout.
  The guarded USB and wireless suites passed on separate boots after
  the early stress failure described below.
- [x] Normal `ce3c583f87b6` passed both suites on the same boot.
  Each UART matched 86,528 USB bytes and 65,536 concurrent wireless
  bytes with zero overflow, framing or UART errors. LED pattern restart,
  both monitors, input rejection, forced handoff and simultaneous USB
  and wireless writers passed. The optional Wi-Fi LED registered a pulse.
  USB echoed 3,840 bytes during a 3.45-second Wi-Fi reconnect. Headless
  Chrome connected to the paired probe, echoed 17 bytes and reconnected.
  The final check used live mode with both UARTs released.
- [ ] Test a wired peer and independent power when available. The
  standalone restart budget has native coverage only. The passing
  bench runs do not establish long-term radio reliability.

### Open hardware issue

During some dual USB stress runs the station retained an address but
stopped receiving. LED writes then timed out or returned `-EIO`. USB
remained usable. On guarded `ce3c583f87b6` a run starting five seconds
after boot matched all UART bytes but failed the LED test. The first
failed radio check appeared while the station still reported online.
The guarded and normal runs starting around 18 seconds passed. The
timing difference does not establish a cause or a workaround.
Similar behavior is reported
in [Zephyr #126283](https://github.com/zephyrproject-rtos/zephyr/issues/126283)
on a different board with the same radio. No common root cause has been
confirmed. Polling the wrong wake level, lowering the clock to 5 MHz and
blocking worker preemption did not reliably prevent it. The current code
uses the board clock, a bounded active-low wake check and independent
radio health checks. It does not mask USB or UART interrupts for SPI.
A wake check alone cannot recover a silent chip.

A temporary guarded diagnostic that masked selected interrupts during
SPI stopped responding during USB stress. Its software timer did not
produce an observable BOOTSEL return. That experiment is excluded from
the branch. A physical BOOTSEL reconnect restored the board before the
final checks. The hardware watchdog and radio health changes came after
the two review passes and were checked locally as described above. Keep
physical recovery available and follow the [hardware procedure](hardware.md).
