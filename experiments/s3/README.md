# Native USB transport experiments

For an isolated, positively identified ESP32-S3 N16R8 only. Remove all target
wiring. The tests use internal UART loopback and can transmit externally.
Never install these lab images on a working probe. They replace its firmware.
Keep a private full-flash backup and prove ROM recovery first.

Run `./probe setup --esp` on Linux. Use `./probe s3-lab guard` to build the
10-second recovery experiment. The other variants request ROM download
after 40 seconds. The timer cannot recover a hard hang. Keep physical BOOT
and RST available. Builds under `out/lab40-<variant>/` never flash hardware.

| Variant | Exercise | What a pass means |
|---|---|---|
| dual | Standard A and B CDC plus vendor request 0x51 | Independent USB echoes. With --raw-usb also checks internal UART readiness and EP0 data echo. |
| reduced | Three CDC functions without interrupt IN endpoints | Whether the OS binds all three serial drivers and passes bytes. Experimental descriptors only. |
| mux | Fixed-size frames over one CDC function | Routes A/B/C through hardware loopback and reads a separate management record. |
| bulk | Upstream Zephyr sample vendor bulk echo | Host access and exact packet transfers plus the EP0 readiness query. |

Set `TZNPROBE_LAB_SERIAL` privately to the verified USB serial of this lab image.

After installation, identify the temporary device anew by its physical USB
path. Run `./probe s3-lab dual --port BUS-PORT --raw-usb` with the actual
path and variant. Raw USB operations require local device access. No other
serial ports are opened. The experimental USB IDs are for local tests only.

The mux record is 64 bytes with a one-byte channel, one-byte sequence and
62 payload bytes. Channel 3 returns a UART readiness mask in the first
payload byte. The harness rejects short and incorrect replies. This is
an experiment with a single outstanding request, unsuitable for streaming.
A production transport needs bounded queues, per-channel flow control,
session ownership and resynchronization after disconnect.
