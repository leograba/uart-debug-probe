# Firmware management qualification

- [x] Validate normal and guarded descriptors and protect the final 16 KiB.
- [x] Review the shared updater and all three OS discovery paths. Reject ambiguous targets.
- [ ] Test CLI, GUI, downloads, packaging, legacy manifests and guide. Review release changes.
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
