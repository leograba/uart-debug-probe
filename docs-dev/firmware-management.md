# Firmware management qualification

- [x] Validate normal and guarded descriptors and protect the final 16 KiB.
- [x] Review the shared updater and all three OS discovery paths. Reject ambiguous targets.
- [x] Test CLI, GUI, downloads, packaging, legacy manifests and guide. Review release changes.
- [ ] Verify idle USB and Wi-Fi, guarded ROM return, normal install and pairing retention.
- [ ] Rehearse all platforms. Publish from main and verify downloads, attestations and Pages.

Initial baseline on the authorized, disconnected-target Pico W was normal firmware
2.0.0, idle with Wi-Fi online. Four private endpoint keys matched the previously
imported profile. No flash snapshot will be restored over pairing storage.

Claude Fable 5.2 reviewed the updater and firmware once, tools disabled.
Corrections include traversing Windows composite interfaces, skipping
host-only and incompatible releases, checking both Linux mount flags, a
fresh uptime check and reporting busy and late flush errors. Linux and
Windows GNU cross-target Clippy passed. Seven Linux updater tests include
rehashed corrupt UF2 blocks, a descriptor spanning blocks, cancellation,
legacy and future releases, wrong ROM identifiers and busy sessions.
The initial USB dry run accepted the normal image without rebooting.
Windows and macOS storage handling still needs physical qualification.

Claude Fable 5.2 reviewed the apps and delivery workflow once with tools
disabled. A failing GUI test reproduced a stuck worker channel. The UI
now drops its sender, shows approval errors and releases controls if
the worker stops. CLI JSON failures include an operation, stage and
conservative device disruption flag. Both OS write paths re-resolve
the selected drive. The legacy console response includes revision and
image. The profile resolver accepts aliases and serials. Pages checks
out the whole project. Local assembly with real firmware and fixture
archives produced 15 assets. Older host-only manifest tests passed.
Any addition to the strict firmware metadata must increment its schema.

## Distribution and trust

The release contains ten host archives, a normal RP2040 Pico W UF2,
its JSON sidecar, FIRMWARE-NOTICES.txt, release.json and SHA256SUMS.
A release tag identifies the host workspace. The UF2 name carries the
independent version from app/VERSION. A firmware source change should
increment that version. Same-version builds can have different revisions.
CI must build both variants, package only the normal build and recheck
the metadata against the workflow commit during assembly.

The project owner chose to ship the existing prototype USB pair and the
complete image including the unmodified CYW43439 resources. The pair is
shared and has no project-specific allocation. The pinned HAL references
[Cypress terms](https://github.com/zephyrproject-rtos/hal_infineon/blob/eae914ed1ad0b54af28191d13da9b8e98fb5cb2b/zephyr/blobs/license.txt)
that condition firmware distribution on installation. The upstream WHD
resources include a [permissive binary license](https://github.com/Infineon/whd-expansion/blob/release-v1.1.0/WHD/COMPONENT_WIFI5/resources/LICENSE-permissive-binary-license-1.0.txt).
The [regulatory data](https://github.com/Infineon/wifi-resources/tree/release-v2.0.0)
has separate provenance. Retain notices and review the exact files and
terms on every change. No independent clearance or USB assignment is implied.

The apps trust GitHub over platform TLS and the user's private profile.
They check GitHub asset digests, the manifest and metadata and the UF2
itself. The private .firmware cache stores receipts by SHA-256 for
offline verification. A local custom build requires explicit trust. A
checksum cannot prove authorship. Verify the workflow attestation with
`gh attestation verify FILE --repo leograba/uart-debug-probe` when needed.

## Installation boundary

- Firmware checks are explicit and look through the most recent 30
  GitHub releases. Ignore previews and incompatible versions. File
  imports require a cached receipt or the current compatible digest.
- Close both UARTs, monitors, diagnostics and local writers. Hold console
  DTR until ROM enumeration. Version 2.1 reserves both bridges on BOOTSEL.
  Legacy 2.0 firmware has only host preflight checks.
- Match the USB location through Linux sysfs and mountinfo, Windows PnP
  and Storage via Windows PowerShell, or macOS IOKit and diskutil. Require
  a writable FAT root and RP2040 ROM marker. Manual recovery needs a
  physical model check. Swapping a board at the same port during recovery
  cannot be excluded by software. Keep the cable connected.
- Verify each block against the application range ending at 0x101fc000
  exclusive. Do not restore a flash snapshot over pairing. Confirm fresh
  uptime, identity and the running descriptor after the write. Treat any
  unconfirmed write as indeterminate and never retry automatically.
