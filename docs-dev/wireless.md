# Wireless probe

Keep USB available from power-on. Ship RFC 2217 inside authenticated TLS
on the two UART ports. Pair via the physical console. Keep the network
off until explicitly provisioned. A local companion adapts secure sessions
for pySerial and the browser without exposing the management console.

- [ ] Separate UART ownership from USB DTR. Test contention, reset and cleanup.
- [ ] Exercise the streaming RFC 2217 codec with real pySerial negotiations.
- [ ] Verify secure startup, storage, discovery, DHCP and reconnection.
- [ ] Bound the memory and latency of both writers and read-only monitoring.
- [ ] Test the terminal, document pairing, recovery and remaining limits.
- [ ] Request one Fable 5.2 review per major change and at most one recheck.
- [ ] Verify clean builds, guarded recovery, USB and wireless on the Pico W.
