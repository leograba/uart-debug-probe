# Target control in host 3.8 and firmware 2.3

## Contract

Keep one RP2040 Pico W image. USB and authenticated Wi-Fi use the same
dispatcher. A logical channel is the UART number on an identified probe.
Each channel has four ordered outputs. Reset and button stay on GP2/3 and
GP10/11. Supply enable and strap add GP4/5 and GP12/13. See
[fixture setup](../user-docs/control.html) for polarity and failure modes.
The board never runs scripts, installs a target OS or infers target state.
The lab controller owns scheduling, image choice, flashing, verification,
fault handling and cleanup. An output report is evidence of firmware intent.
Electrical observations remain null.

- Host schema 1 and the original UART identity stay valid. Schema 2 declares
  connected signals and optionally a single named method, cold_boot or reset.
  Configuration and removal require the identified USB console, both channels
  idle, an expected revision and confirmation. The probe keeps NVS records 1
  and 2 for pairing and records 3 and 4 for each fixture. The wireless grant
  is bound to the current control record. Pairing changes invalidate grants.
  Do not erase settings or rotate keys as an upgrade step.
- A USB control session enters shell bypass before the hex frame, keeping
  owner bytes out of history and echo. Wi-Fi uses the existing control PSK
  on port 4200 with one binary request per session. No new listener or
  permanent firmware thread. TP1 legacy pulses still work with the original
  permissions. The extended buttons mask is not a revocation of TP1.
- A TP2 request is 56 bytes. Starting at offsets 0, 3, 4, 5, 6, 10, 18, 34,
  40 and 48 are magic, channel, opcode, expected output mask, revision,
  operation ID, opaque 16-byte owner, three u16 millisecond delays, previous
  ID and an 8-byte nonce. Integers are little-endian. The 44-byte reply
  carries magic, errno, revision, current ID, time to next step, polarity
  bytes, wireless flag, button mask, outcome, applied mask, leased flag,
  channel, last accepted ID and echoed nonce. The active hold ID can differ
  from the last accepted supply command. History is bounded to this state.
  Reconcile locally after a lost reply. Never retry an uncertain write.
- Each control action is compiled against both the host target and live
  fixture. The core compares the reviewed mapping, revision, levels,
  timings and preceding ID before submission. Firmware rechecks levels,
  ID and revision atomically with actuation. Sequence transitions use
  preallocated storage and a timer independent of the transport. A lost
  host cannot stretch a hold. A submitted recipe can finish after the host
  stops watching. Explicit cancellation drops temporary signals and leaves
  supply as applied. Poll for final outcome before declaring completion.
- Leases are per channel across transports. A 30-second expiry releases
  temporary holds. The isolated worker renews every 10 seconds, fails closed
  on uncertainty and never automatically reclaims. USB break-lease denies
  wireless extended access until restart. A radio recovery restart could
  cut supply, so active fixtures block it as well as storage, diagnostics
  and normal reboots. Hardware watchdog, reset and power loss can still
  interrupt power. Provide independent hardware protection.
- Direct control, desktop, MCP, workflows and HTTP call the same Rust
  Controller. MCP requires inspection permission before device access and
  separate operation permission. A fresh connection or changed control key
  invalidates the approval scope. Fixture provisioning stays USB-only.
  A timing change in a workflow cannot silently add a second physical step.
  UART capture proceeds while a recipe runs, with a bounded 1 MiB buffer.
- One service instance pins one target. Each exchange resolves the installed
  mapping again. Changing it requires a new instance. No LAN binds. The
  normal listener uses a private, exclusive bearer file and rejects browser
  origins. GET /v1/openapi.json and /v1/actions expose the contract. Review
  [worker deployment](../user-docs/workers.html) before enabling direct
  writes. Use --reserve with --control for authenticated ownership without a
  second listener. The isolated port trusts **all processes on its loopback**. An
  external scheduler must reserve UART and control together. Never rely on
  the channel lease to enforce access to the entire host or network.
  Stop service, drain both channels and verify idle before maintenance.

## Qualification

From a prepared Linux checkout run the host commands in AGENTS.md. Run
the following checks sequentially with target/debug on PATH and the
locked dev/interop.lock environment on PYTHONPATH, as in release.yml.

| Command under .probe/runtime/bin/python | Evidence |
| --- | --- |
| dev/control_check.py | Synthetic TLS frames, split/lost replies, bounded workflow, CLI and stdio MCP approvals |
| dev/lab_check.py | HTTP auth, worker scope, lease contention, renewal, revocation, stock labgrid digital output, reset and power drivers |
| dev/remote_check.py | Linux only, temporary loopback coordinator, exporter, ser2net bound to loopback, synthetic PTY, RemotePlace acquisition and serial round trip |
| dev/client_check.py | Legacy serial, virtual port, workflow, history and agent regression |
| dev/assistant_check.py | Provider preview, redirect policy and ACP |

Optional LAVA mode sets LAVA_ROOT to a staged Debian tree containing
lava-common, lava-dispatcher and lava-server. Include the tree's
usr/lib/python3/dist-packages and voluptuous on PYTHONPATH. Lab check
renders the generated assignments with the shipped BeagleBone Black
template, validates the device schema, parses DeviceDict and runs commands
on the simulated endpoint. Tested with 2026.10-2 and voluptuous 0.16.0.
The remote test passed with labgrid 26.1, ser2net 4.6.2 and gensio 2.8.6.
The 4.6.0 / 2.8.2 combination timed out during purge. No production
coordinator or target board is involved. The test intercepts ser2net's
listener argument to restrict it to loopback. Stock deployments need
network-level isolation and firewall rules.

The 2.3 builds used 264696 bytes of static RAM, leaving 5640 bytes.
Recompile application units from out/normal/compile_commands.json with
-fstack-usage and separate object paths for frame estimates. Largest
individual application frames measured in bytes were service 304,
receive_control 216, control_frame 160, fixture_run 112 and fixture_cmd
168. Shell and network worker reservations are 5120 and 7168 bytes.
These are static compiler estimates, excluding runtime nesting, library
frames and interrupts. They do not measure stack high-water marks.

Before physical validation follow [hardware.md](hardware.md). Identify
the exact isolated board and port, protect the existing five credentials,
exercise guarded timed return twice including delayed dual UART traffic,
then test the same clean revision normally. Compare stored roles before
and after, check both UARTs and all five endpoints, and enable extended
wireless access only for the test. Exercise both channels, competing
owners, revocation, long holds, cancellation and timing. Clear both
records over USB and verify live, idle and online. Record failures and
distinguish internal loopback and software state from physical measurements.

## Independent review

Claude Fable 5.2 in print mode with tools disabled reviewed five groups
once each. Firmware findings led to emergency release during legacy
cooldown, key revocation, and the local lease override. We retained
the active-supply reboot interlock for power continuity. Core findings
led to per-exchange correlation and an atomic prior-state check.
Interface review led to explicit inspection approval, key-bound grants,
rejection of extra timing fields and interruption reporting. Service
review led to bounded connections and request reads, serialized access
during renewal, SIGTERM cleanup and configurable signal holds. A lost
renewal still stops the worker deliberately. Delivery review led to a
version check, narrower firmware artifact selection and a same-release
guide regression. The app verifies same-release firmware by matching
commit, release metadata, sidecar, asset digest and embedded descriptor.
Legacy pins only apply to carried bundles. Pages follows successful tag
workflow completion and gates deployment on the latest stable version.
