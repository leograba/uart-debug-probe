# ESP32-S3 USB qualification

Development status only. See the [lab commands](../experiments/s3/README.md).
No ESP image in the stable Pico distribution should be used for this board.

## Physical observations

An unwired N16R8 on Linux reported ESP32-S3 revision 0.2, 16 MiB flash and
8 MiB embedded PSRAM. Native USB ROM Serial/JTAG and OTG download presented
different USB identities and different casing of the same serial. Recovery
must match both physical location and private identity. Neither USB-UART
bridge was opened. A full private backup verified against flash.

An RTS reset left the loader stub running. Watchdog reset booted Zephyr.
After OTG operation, warm reboot initially selected the OTG ROM. It stopped
answering after a flash query. Clearing the RTC USB PHY override before ROM
entry restored Serial/JTAG. Linux could retain a stale device node after
timer expiry. A scoped USB reset of the unresponsive lab device triggered
rediscovery. Verify the new identity before any further operation.

## Prototype results

- B. Two CDC interfaces carried independent random echo streams. This alone
  only tests USB, with no claim about the external pins.
- E. Removing notification endpoints exposed three control/data interface
  pairs. Linux bound no CDC driver and produced zero serial devices. A
  management query succeeded, distinguishing this from total USB failure.
- C1. UART0 received stray bytes including ESP cache diagnostics. Clear the
  FIFO, disable early HAL logging and use the USB controller without DMA.
  With those changes five successive runs each returned 64 blocks of 62
  random bytes per UART through internal hardware loopback, interleaved with
  64 management queries. Requests were sequential and throughput was limited
  by the experiment. A concurrent streaming implementation is still required.
- C2. The Zephyr sample bulk function passed two runs of 128 packets each
  with interleaved readiness queries. Raw USB requires device permissions.
  This test does not implement UART multiplexing.
- B2. A vendor IN request returned the readiness mask for all three UARTs.
  Vendor OUT failed with a pipe error for 1, 8, 32, 63 and 64 bytes, even
  with DMA disabled. This is a result for this implementation. It is not a
  general hardware limitation. A third asymmetric channel would also violate
  the uniform virtual-port requirement.

## Decision

Use one conventional CDC port carrying framed data for three equivalent host
ports and independent offline management. It preserves stock host USB serial
drivers without raw USB permissions. Linux PTYs, macOS PTYs and Windows
virtual COM pairs remain host adapters. Verify OS-specific behavior before
claiming cross-platform hardware qualification. No native port is assigned
preferentially to an individual target. Keep the Pico W's existing three CDC
functions intact.

The production design uses the second tested CDC function for the existing
management console on the same cable. The other function multiplexes all
three targets. No target owns a dedicated port. The selection remains
provisional through sustained mixed traffic and reconnect qualification.

Claude Fable 5.2, tools disabled, reviewed the USB experiments once.
Its findings included prototype head-of-line blocking, missing framing
recovery, host ownership, hardware watchdog coverage and setup idempotency.
The pinned vendor request API does return a net_buf pointer for IN. The OUT
stall remains unresolved. No shipping protocol depends on vendor requests.
The lab now checks private serial identity and descriptor patch applicability.

## Integrated firmware and host qualification

Use `./probe setup --esp`, then `./probe build --esp --guarded`. The guard
requests ROM download after 90 seconds. Check the ROM identity again before
using `./probe build --esp`. The flash image is a single S3 ROM binary at
offset zero. Preserve the storage partition beginning at 0x3b0000.

**Private bench evaluation only.** The temporary [1209:0001](https://pid.codes/1209/0001/)
identifier is shared with other experiments. Do not redistribute devices
with it. The project owner approved public downloads for private bench
evaluation for v4.0.0 and v4.1.0. The registry terms address hardware and do
not explicitly authorize public binary downloads. No vendor approval
is claimed. Keep the warning in both apps, release notes, notices and guide.
A general-use release still needs a suitable identity.

Claude Fable 5.2 reviewed the evaluation change once. The shared notice
ships inside the Rust crate, the tests distinguish host v4.1.0 from
firmware 3.1.0 and reject other versions, and CLI JSON warnings reuse
the progress event. Publication checks the draft text and packaged notice.
Rehearsal uses the normal non-publishing path. Check the tag commit
against the rehearsed commit before publication and never reuse a tag.

### Shared USB identity review

The [Espressif FAQ](https://docs.espressif.com/projects/esp-faq/en/latest/esp-faq-en-master.pdf)
ties default TinyUSB PIDs to TinyUSB. Both CDC functions here use Zephyr
USBD. Matching the class codes alone does not establish eligibility.
The [fixed Serial/JTAG controller](https://docs.espressif.com/projects/esp-idf/en/stable/esp32s3/api-guides/usb-serial-jtag-console.html)
has only one CDC port. Using it would require separating management and
target frames on one stream and distinguishing running firmware from ROM
before opening a recovery session. Never copy the ROM ID into OTG descriptors.

For a shared ID, validate the product on every OS. Windows discovery in
`tznprobe-transport` currently treats a replacement S3 pair as dedicated.
Before switching, test rejection of unrelated devices with matching IDs,
serial lengths and interface counts, including during firmware selection.

The [Raspberry Pi registry](https://github.com/raspberrypi/usb-pid)
lists 2E8A:0004 for historical PicoProbe. Preserve legacy discovery.
No general permission for the current three-CDC layout was identified
in the SDK UART entries. Review the Pico identity independently.

The console is interface 0. Interface 2 carries framed traffic for all
three channels. The native host worker owns interface 2 and each client
owns one channel. A failed exchange ends the session. Writes of unknown
outcome are never replayed. The USB console remains available during data
transfer. Closing the diagnostics console ends internal loopback.

| Channel | UART | TX | RX | Reset | Button | Supply | Strap |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A | 1 | 17 | 18 | 4 | 5 | 6 | 7 |
| B | 2 | 15 | 16 | 8 | 9 | 10 | 11 |
| C | 0 | 13 | 14 | 12 | 1 | 2 | 21 |

Linux tests returned distinct random 1024-byte streams on all three
channels concurrently via separate CLI processes on USB and again via
TLS. Six simultaneous TLS connections plus repeated control requests
returned the expected permission error for unprovisioned physical control.
Association is asynchronous. Wait for the interface to leave dormancy
before checking DHCP. The same stored credentials survived reflashing.
These tests used internal UART loopback. Physical pin behavior, RGB
placement, wired fault injection and other host OSes remain unverified.

Firmware review by Claude Fable 5.2, pass 1. Enabled error interrupts after
confirming the pinned Zephyr ISR already latches and maps the error bits.
Isolated TX pads in self-test, corrected the TP1 bound for channel C,
bounded receive processing per IRQ lock and distinguished normal watchdog
restarts from guarded recovery. The existing ownership check rejects a
network writer while USB owns a channel. Retain fail-closed behavior for
lost replies. A hung device before watchdog initialization may still need
manual recovery.

Host review by Claude Fable 5.2, pass 1. Profile imports use the source
profile version when supplied. Include profile.toml with a delegated
control key to avoid ambiguous pin previews. A worker startup lock now
precedes negotiation and the per-user address appears only after HELLO.
Incomplete local frames expire. Public status and detach reject the
reserved worker channel. The worker uses the data handshake independently
of the console. On Linux, killing the first CLI left the other two channels
active. A replacement client reopened its channel and all three returned
distinct random payloads with the diagnostics console held open.

### Idle Wi-Fi qualification

On the USB-powered S3, keep the station awake and request a 500 mA USB
configuration. This trades higher idle current for continuous reception.
Check the merged guarded and normal configurations for disabled Bluetooth
and station power saving. After association and again after USB
`wifi reconnect`, require `modem_awake_at_join=1` from `wifi status`.
The flag reports the driver readback at association. It does not measure
current or establish continued network reachability.

With minimum modem sleep, two idle tests ended on a failed host neighbor
lookup while USB reported online. Both recovered without rebooting. Host
Wi-Fi reassociations also occurred, so attribution remains uncertain.
For the idle change Claude Fable 5.2 review pass one identified coexistence
and silent driver fallback risks, prompting the checks above.

### Bench result, 25 December 2026

The project owner accepted the observed endurance and independent recovery
for 4.0. On Linux, Pico W firmware 70d584a56ea6 and S3 firmware b4c8d019f9d6
completed 437 paired checks spanning 14 h 23 min 5 s. Each check verified
USB identity, normal firmware, idle channels and authenticated Wi-Fi monitor
connections to both Pico channels and all three S3 channels. Both reported
zero radio failures during those checks. This was an idle test with no
external wiring or sustained UART traffic.

The next Pico TCP connection failed with host error 113 after a host Wi-Fi
reassociation. Both probes subsequently passed without a reset or manual
network intervention. Further attempts also encountered reachability errors
during host roaming. The cause remains unresolved. There was no uninterrupted
24-hour pass. Do not combine attempts or claim immunity to network changes.

In a separate Linux test, the Rust CLI attached all three S3 virtual ports
at once using native USB, then repeated the test over Wi-Fi. Each channel
round-tripped a distinct 512-byte binary payload at 115200 baud before and
after reopening all three ports. The same three symlink paths worked across
transports. Detach removed the links. The S3 used internal loopback, so this
checks host routing and channel isolation without testing external wiring.
Both boards returned to idle live mode with authenticated monitors reachable.
