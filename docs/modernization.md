# Modernization checklist

Target a single RP2040 Pico W with independent live UART sessions. Preserve
the shell and external diagnostic commands. Keep the board in BOOTSEL until
all off-device checks and both images are ready.

- [x] Inspect the baseline, USB identity, unrelated serial ports and disk space.
- [ ] Review important changes with Claude Fable 5.2, at most two passes per change.
- [ ] Isolate and pin Zephyr, the ARM SDK and host dependencies.
- [ ] Rebuild the bridge, session control, diagnostics and ROM recovery.
- [ ] Check failure paths in native and host tests. Build both image variants.
- [ ] Validate timed and explicit recovery, then test the final image.
- [ ] Verify the quick start, local checks and manual CI definition.

Record the actual results and remaining gaps below before closing this change.
