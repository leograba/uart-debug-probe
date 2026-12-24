# Firmware management qualification

- [x] Validate normal and guarded descriptors and protect the final 16 KiB.
- [x] Review the shared updater and all three OS discovery paths. Reject ambiguous targets.
- [x] Test CLI, GUI, downloads, packaging, legacy manifests and guide. Review release changes.
- [x] Verify idle USB and Wi-Fi, guarded ROM return, normal install and pairing retention.
- [x] Rehearse all platforms. Publish from main and verify downloads, attestations and Pages.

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

The release contains eight host archives (ten up to 3.7.0, which
included macOS Intel), a normal RP2040 Pico W UF2,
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

## Device qualification

Linux x86-64, original RP2040 Pico W, targets disconnected, firmware
built from `7c2ed2a`. The existing 2.0.0 console accepted a dry run and
USB BOOTSEL entry. The guarded 2.1.0 build joined Wi-Fi and returned
to the same ROM port on its timer. Another guarded boot accepted the
LED pattern in isolation, including seven pulses, stop and restart.
The firmware console identity and manual BOOTSEL recovery path worked.
The CLI wrote the normal image, verified its running descriptor and
then successfully tested a same-version reinstall from running mode.
A dry run rejected an unapproved reinstall and an open UART. Both left
the board running.

During the combined stress test each UART returned all 86,528 bytes with
no counted transfer errors. The LED test that followed failed on both
guarded and normal boots with a CYW43 I/O error. This reproduces the
[known radio issue](wireless.md#open-hardware-issue). Reboot restored
service. The combined stress test remains a failure.

After the reinstall, both USB and Wi-Fi physical client suites passed
with internal loopback and the existing profile. Checks included
pySerial, Miniterm, labgrid, gensio, the CLI terminal, picocom, tio,
minicom, monitor exclusion and virtual-port reopen and detach. No
pairing rewrite or backup restore was needed. The probe still reported
Wi-Fi online and both UARTs idle nearly nine hours later. These tests
exclude external UART wiring and physical macOS or Windows flashing.


## Release verification

The [manual rehearsal](https://github.com/leograba/uart-debug-probe/actions/runs/50613958432)
passed and assembled 15 files without publishing. The
[tag build](https://github.com/leograba/uart-debug-probe/actions/runs/50616222907)
published [v3.1.0](https://github.com/leograba/uart-debug-probe/releases/tag/v3.1.0).
Both CI firmware artifacts and the downloaded UF2 matched the tested
1,028,608-byte normal image byte for byte. Its SHA-256 is
`dcc23a57bf7684345dc79faacc461a09a3561f752236e172614161584e9d7655`.

All 15 downloaded assets passed GitHub attestation verification against
the tag, commit and release workflow. The manifest, complete checksum list,
firmware descriptor, archive contents, host architectures and embedded font
notices passed independent checks. The downloaded Linux x86-64 GUI and
CLI identified the running firmware as current. The CLI downloaded the
official UF2 and passed online and cached offline dry runs. The downloaded
CLI passed the labgrid guide example, synthetic client checks and a final
physical Wi-Fi client run. Both UARTs returned to idle with Wi-Fi online.

The [Pages deployment](https://github.com/leograba/uart-debug-probe/actions/runs/50618646908)
succeeded. All 11 public HTML pages matched a fresh local build. The
cover included links to all 15 assets and featured labgrid.

## Host-only releases

For hosts 3.2 through 3.5, publish the exact three firmware files from v3.1.0.
The workflow checks the original tag, commit, signing workflow and hashes
and rejects firmware source changes. The new release attestation covers
redistribution of those files. The original attestation identifies their build.
The manifest keeps the host commit and sets firmware to null so 3.1 clients
continue to search older releases. New clients recognize bundled_firmware
and firmware_source_tag and check the pinned digest and original source.
When changing firmware, restore the direct build and same-commit manifest
and retain support for reading older bundles.

Host 3.7 carries the three firmware 2.2.0 files of v3.6.0 the same way,
because a rebuild at a new revision would make every updated probe report
"same version, different build". `BUNDLES` in `dev/release.py` and in
the firmware crate list both carried images. The 3.7 workflow used
`CARRIED` to select a pinned tag, commit and digest. 3.1 to 3.6 apps skip the 3.7
manifest and find v3.6.0. The 3.7 release tool verified downloaded files.

Claude Fable 5.2 (`claude-fable-5-2`) reviewed this change once and found
no blocking defect. Added after it: tests for an earlier bundle, a known
image under another tag and changed notices, the consistency test, a
type check on the source tag and a wider attestation lookup. Left as
is: the diff guard covers the same paths as for 3.2 to 3.5.

## Host 3.8.1 and choosing the firmware source

Host 3.8.1 changes only the desktop app. It carries the three firmware
2.3.0 files of v3.8.0. The choice is no longer edited by hand for each
release. `release.py source` compares `app`, `west.yml`,
`requirements.lock` and `dev/firmware.py` with the commit of `CARRIED`.
Unchanged inputs select the carried files: the workflow downloads them
from that tag, checks their original attestation and pins, and writes
`bundled_firmware` with `firmware_source_tag`. Changed inputs select a
build at the release commit and require a new firmware version. The
validate job decides in its full checkout and passes `FIRMWARE_SOURCE`
to the jobs with shallow checkouts. After a release that builds
firmware, add its entry to `BUNDLES` in `dev/release.py` and in the
firmware crate and name it in `CARRIED`. Apps up to 3.8.0 do not know
the v3.8.0 bundle, skip the 3.8.1 manifest and find v3.8.0.

Claude Fable 5.2 (`claude-fable-5-2`) reviewed this change once and found
no blocking defect. Added after it: the validate job refuses a host-only
release while `CARRIED` names an older firmware release, the variable is
scoped to the steps that need it, tests for the `source` line and the
`firmware` action, and the dead 3.8.0 version check is gone. Left as is:
the build path accepts any firmware version other than the carried one.
The same model reviewed the desktop app's Target control view once, also
with no blocking defect. Its points are listed in that commit.

The [rehearsal](https://github.com/leograba/uart-debug-probe/actions/runs/51066313783)
from a branch took the carried path: 13 files, checksums valid, the UF2
byte-identical to v3.8.0's. The [v3.8.1 release](https://github.com/leograba/uart-debug-probe/actions/runs/51068960231)
published 13 assets with attestations, and the
[Pages deployment](https://github.com/leograba/uart-debug-probe/actions/runs/51071662304)
links its downloads. On Linux x86-64 the downloaded 3.8.0 and 3.8.1
command lines both report firmware 2.3.0 as current on an unwired Pico W:
3.8.0 through the v3.8.0 release, 3.8.1 through the v3.8.1 manifest. The
downloaded desktop app read that probe's control state over USB. Windows
and macOS archives were built and tested in CI only.

## Firmware 2.2 distribution

3.6 returns to same-commit host and firmware assembly. The boot seed
and UART profile remain layout 1 in the original NVS partition. The
optional control record has a separate ID. The original USB provisioning
and UART protocols remain available for older hosts. The new operations
require a 3.6 client. See [wireless](wireless.md) for downgrade behavior.

Claude Fable 5.2 reviewed the release changes once. Added rejection of
unexpected draft assets, an exact post-upload comparison, negative tests
for commit mismatch and pinned manifests on new builds, plus a digest
and sidecar check for Pages. Reproduced acceptance of a mismatched digest
before correcting it. Verified the 3.2 release against the new guide.
The client suite invokes the workflow tests using a synthetic server.

## Firmware 2.3 distribution

Host 3.8 packages the validated normal image built by `./probe check`
at the same commit as the apps. Set GITHUB_SHA to the full commit when
rehearsing locally. The firmware action prepares the UF2, JSON metadata
and notices. Assembly expects these and eight host archives, then adds
release.json and SHA256SUMS. Earlier bundles remain readable only for
released guides and clients. The pinned historical hashes are independent
of the digest of a newly built UF2. The release workflow checks for an
application version change when firmware inputs change. Pages waits until
at least 3.8.0 is stable before deploying the guide with target controls.

Firmware status now includes fixture_busy. The host checks it before
software BOOTSEL. The device checks again while reserving storage. Release
worker leases, finish temporary actions and turn off supplies explicitly.
No updater should automatically switch target power. Hardware BOOTSEL
bypasses these checks. Disconnect targets before entering ROM. See
[target control](target-control.md) for the new NVS records and review.

## Host 4 and two firmware images

The host selects the board before acquisition. A normal Pico W image is
a UF2 with layout 1. An ESP32-S3 N16R8 image is a BIN with layout 2 and
offset zero. The build checks its flash boundary against the generated
storage partition. The manifest keeps the original firmware entry and
adds esp_firmware. Each image has a separate sidecar, digest and embedded
descriptor. The guide reads the release manifest to select its downloads.

Use native USB only for S3 recovery. A USB Serial/JTAG entry is a candidate
until loader sync, chip, flash size and MAC checks complete. The operator
confirms the module variant for manual recovery. The Rust writer uses
espflash with no initial reset, verification enabled and watchdog reset
after writing. A successful return requires the matching runtime identity,
location, uptime and descriptor. Keep the target harness disconnected.

Linux dry runs accepted each board's own image and rejected both crossed
pairs. A Rust write left the S3 in software-forced ROM. Independent
esptool verification confirmed the digest before a watchdog reset. The
corrected Rust CLI reinstalled the image from a running S3 and confirmed
re-enumeration and firmware identity. Private IDs block tag publication.

Two tools-disabled review passes by Claude Fable 5.2 covered maintenance
and release assembly. The host derives its USB IDs from the board config.
A tag requires a production identity and the build checks the resolved
Kconfig and storage boundary. A manual rehearsal does not publish a
release. The S3 writer stays locked through reset. In espflash 4.7.0,
write_bins_to_flash calls finish with reboot enabled and the ESP target
calls reset_after. Its automatic watchdog policy can skip forced recovery.
Use NoResetNoStub and explicitly call the S3 RTC watchdog reset after a
successful write. Each app creates fresh progress state per operation.
Local packaging with both firmware images and synthetic host archives
verified the 13 manifest entries and both guide-generation paths.
