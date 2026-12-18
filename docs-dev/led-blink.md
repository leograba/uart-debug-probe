# External loopback indicator

- [x] Recover the pattern from `led-blink` at `8bb4978`. Only external
  loopback blinks. Preserve the three short and three long pulses.
- [x] Use upstream CYW43 GPIO and provision only the required Infineon blobs.
- [ ] Isolate blocking writes from forwarding and cancel on every mode exit.
- [ ] Exercise timing, cancellation, errors and both images off the board.
- [ ] Review the change with Claude Fable 5.2, at most twice.
- [ ] Check guarded recovery before normal installation. Separate driver
  acknowledgements from visual confirmation and wired loopback evidence.
