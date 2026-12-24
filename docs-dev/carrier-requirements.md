# Carrier discovery brief

Status is concept only. [The public sketch](../user-docs/carrier.html)
links to a user-initiated issue draft. Count volunteered feedback only.
No component selection, electrical approval, production date or orders.
Validate demand before layout work.

## Requirements to validate

- Preserve the original Pico W, antenna keep-out, accessible USB,
  status LED and physical BOOTSEL. Allow maintenance with target harnesses
  mechanically in place but electrically disconnected. A physical output
  inhibit must operate independently of host, firmware and wireless state.
- Label channel and direction on two keyed, replaceable harnesses. Preserve
  GP0/1 and GP8/9 UARTs. Reserve GPIOs as in the
  [control contract](target-control.md). Include test points, strain relief,
  mounting holes and unambiguous orientation. Plan for rack service and
  traceable port-to-asset identity. No fixed vendor header assumption.
- Establish target voltage range, isolation, ground references, UART speed,
  ESD, creepage and thermal requirements per deployment. Verify level
  translation when either side is off. Prevent back-power from all signals.
  Keep fixture power independent of target supply and USB load limits.
- Separate rated, fused supply switching from momentary button contacts.
  Prefer low-voltage control of an external rated switch. Determine input
  voltage, steady and inrush current, inductive energy, discharge, protection
  and fail state before choosing components. No mains switching assumption.
- Both button lines require protected low assertion and release. Recovery
  needs selectable polarity, external bias, protection against contention
  and a bounded independent timeout. Define inert levels for unplug,
  reset, watchdog, BOOTSEL, boot, update and loss of either voltage domain.
  Check that configuring and clearing the fixture creates no active glitch.
- Provide a visible indication of commanded supply separate from measured
  voltage. Evaluate isolated power-good and strap sensing. Until fitted
  and calibrated, observations remain unknown. Preserve a path for an
  independent fixture cutoff, manual override and per-channel fault LEDs.
- Test against two concurrent targets, lost controllers, reservation handoff,
  long logs during cold boot, a reset-sampled strap and an external
  dispatcher-controlled strap. Check contact bounce and sampling margins
  with a scope and dummy load before connecting real devices. Record
  schematic revision, load envelope and measurements per tested fixture.
- Investigate demand for target USB data switching, boot media selection,
  additional sideband lines, rack connectors and power telemetry separately.
  Keep base hardware usable with serial-only setups, local scripts,
  labgrid, LAVA and user-selected agents. No new firmware variant per board.

## Prototype exit criteria

A reviewed schematic and failure analysis, documented default states,
measured isolation and timing, two-channel load and thermal results,
repeatable maintenance drill, connector drawings and fixture-specific
qualification records are required before advertising supported hardware.

## Two probe implementations

Prototype the same keyed target connector on two interchangeable adapter
cards. Each card routes console TX/RX, reset, button, supply control and
strap by logical channel. See the [S3 mapping](esp32s3.md). Mark direction
from the probe. Keep A and B in identical positions and leave C electrically
open on the two-channel adapter. Prevent reversal and wrong-card insertion.
Require the operator to confirm the board and wiring before enabling outputs.

| Approach | Benefit | Cost to validate |
| --- | --- | --- |
| Separate passive adapters on one protected base | Common fixture harness, independent controller pinouts | More contacts, adapter identification and insertion tests |
| Two dedicated boards | Shorter routing, simpler bring-up | Duplicated protection, assembly and qualification |
| Integrated radio module | Predictable USB routing and LED placement | RF layout, antenna clearance, programming fixture and manufacturing qualification |

Start with passive adapters. Keep native USB, BOOT and RST accessible on
the S3. Leave the bridge connector outside the operating path. Confirm the
RGB pin on each module revision. Scope all TX pins during ROM startup,
self-test, watchdog and firmware replacement. Repeat supply, recovery and
cross-channel isolation tests with three independent dummy loads. A single
USB disconnect must never join the power domains of adjacent targets.
