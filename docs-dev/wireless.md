# Wireless probe 2.0.0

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
