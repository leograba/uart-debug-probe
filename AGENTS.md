# Working on tznprobe

This repository contains a Zephyr application for the RP2040 Pico W and ESP32-S3 N16R8, plus
the native Rust CLI and desktop apps. Read the
[quick start](README.md) and [firmware contracts](docs-dev/architecture.md)
before changing the data path. Keep ordinary edits small. For cross-cutting
changes, record a short checklist with the intended behavior, risks, and tests.
Update it as evidence comes in.

## Development loop

- For host work read [host qualification](docs-dev/tznprobe.md). Keep
  transport selection, profiles and session rules shared between apps.
  Run `cargo fmt --all --check`, `cargo clippy --workspace --locked --all-targets -- -D warnings`,
  `cargo test --workspace --locked` and the synthetic client checks.
  Keep the Linux developer tooling separate from release binaries.
- Use the manual release rehearsal for CI qualification when authorized.
  Pushing a version tag publishes binaries and can deploy Pages. Never
  create or push release tags without an explicit release request.
- Run commands from this checkout. Use `./probe doctor`, then `./probe setup`
  to provision the isolated dependencies. Do not update a parent west workspace.
- Start with a failing regression test for a bug. Use `./probe test` for host
  and native Zephyr tests. Run `./probe check` before delivery. This includes a
  firmware build and static checks. No device is needed.
- Keep the Python lock, manifest, SDK checksums and setup instructions consistent.
  Never commit caches, device backups, logs with serial numbers, or binaries.
- Keep the console independent of the two bridges. Never mix diagnostics into
  forwarded bytes. Preserve byte order on partial writes and quiesce callbacks
  before changing UART ownership. Guard every hardware wait with a deadline.
- Keep developer notes in `docs-dev/` and the user guide in `user-docs/`.
  Update the guide when user-visible behavior changes. See its
  [editing notes](user-docs/README.md).
- Describe behavior changes, evidence, and outstanding risks. Distinguish a
  successful build, native tests, internal UART loopback, and wired tests.
  Use focused commits. Only push when requested.

## Device boundary

- Flash only with authorization and a positively identified supported board.
  Use native USB on ESP32-S3. Leave unidentified COM bridges untouched.
  Recheck the USB topology on each re-enumeration. Never guess a tty index,
  probe arbitrary serial ports, or copy to an unverified mount directory.
- Read [hardware validation](docs-dev/hardware.md) first. Check wiring before
  transmitting. Firmware changes can strand an unattended board. Test the
  guarded image and ROM return before installing the normal image.
- `./probe check` and CI must never open serial devices, flash, or reboot.
  Software recovery depends on functioning firmware. If recovery fails,
  preserve the evidence and complete all independent checks.

## Important changes

For substantial firmware, hardware tooling, dependency or CI changes, request
one independent review from Claude Fable 5.2 (`claude-fable-5-2`) before
delivery. Group related commits so the reviewer can follow the whole change.
Use the local Claude CLI in print mode with tools disabled and provide only
the relevant project code, diff and test evidence. Exclude secrets, device
identifiers, backups and unrelated files. The reviewer cannot edit, flash
or publish. Keep this step outside CI.

Validate findings against the implementation and tests. If a material
correction needs a recheck, allow one targeted second review. **Stop after
two passes per change** and resolve remaining issues with local evidence.
Record the model, pass count, findings addressed and any unavailable review.
Do not silently substitute another model.
