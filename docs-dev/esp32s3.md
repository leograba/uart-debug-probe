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
