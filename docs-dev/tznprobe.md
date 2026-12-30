# tznprobe 3 host qualification

Host version 3.1.0 targets firmware 2.0.x and 2.1.x. Firmware 2.0.1 changes the
product and status labels. Discovery still accepts 2.0.0 and the existing
four endpoint keys. The USB IDs, interface numbers, loopback payload,
pairing frame and wire protocol stay unchanged.

## Boundaries

- `tznprobe-protocol` frames the USB provisioning command and parses
  fragmented Telnet data. `tznprobe-transport` enumerates USB interfaces
  and opens serial or TLS-PSK sessions. It rechecks cached USB mappings
  before use. OpenSSL is built from the locked vendored source.
- `tznprobe-core` owns profiles, transport choice, leases, local monitors
  and the loopback RFC 2217 server. A writer picks one transport at open.
  Disconnects end that session. Never replay writes across a reconnect.
  USB monitors subscribe to a local writer. Wi-Fi monitors use their own
  key and cannot set the writer's framing.
- `tznprobe-virtual` starts a detached instance of the calling executable.
  It owns a PTY or opens the bridge end of a user-provisioned Windows COM
  pair. The worker reserves the UART even with no reader. Local buffer
  overflow can lose bytes. The attachment reports drops via session status.
  Configure framing at attachment time. Use RFC 2217 for live line changes.
- `tznprobe-cli` and `tznprobe-gui` call the same core. The desktop uses
  egui, vt100 and bounded queues. Its colors, sizes and control states
  come from the design tokens in `tznprobe-gui/src/theme.rs`, shared
  with the user guide. Style new widgets through that module. It embeds
  Inter and Roboto Mono from `tznprobe-gui/fonts/`, the one place where
  the repository keeps binary files; their sources, checksums and
  licenses are listed there. Neither executable needs Python or a
  permanently running system service. `./probe` remains the Linux firmware
  and bench harness.

Keep `TZNPROBE_HOME` absolute, local and private. Preserve pending keys
after an interrupted pairing. Avoid logging profile data or session
tokens. The RFC listener accepts one client at a time and trusts local
processes. An idle listener has no UART lease. Stop it in its owning app.
See [firmware constraints](wireless.md) for the dual-USB Wi-Fi stall.

## Repeatable checks

On Ubuntu 24.04 install a Rust toolchain matching
[release.yml](../.github/workflows/release.yml), the firmware prerequisites
in the [README](../README.md) and these additional build and test tools.

```sh
sudo apt-get install libudev-dev libxkbcommon-dev libxkbcommon-x11-0 libgl1-mesa-dri libglx-mesa0 libegl1 pkg-config perl xvfb xauth gensio-bin picocom tio minicom
./probe setup
./probe check
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --workspace --locked
xvfb-run -a target/release/tznprobe-gui --smoke-test
.probe/bootstrap/bin/uv pip install --python .probe/runtime/bin/python --target .probe/interop --require-hashes -r dev/interop.lock
export PATH="$PWD/target/release:$PATH" PYTHONPATH="$PWD/.probe/interop"
.probe/runtime/bin/python dev/client_check.py
```

The synthetic suite runs the firmware C parser on a local TLS connection
using temporary keys and port 4000. Physical mode additionally needs
explicit hardware authorization, both UARTs disconnected, an idle
identified board and a matching paired profile. Read [hardware.md](hardware.md)
first. Add `--profile ALIAS --port USB_TOPOLOGY --via usb` or `--via wifi`
to the final command. It switches both UARTs to internal loopback and
restores live forwarding. Never run physical mode in CI.

## Publication

1. Update the workspace version, refresh Cargo.lock, complete the guide
   and run the checks above. Use the Actions manual rehearsal to test
   the five native runner targets and assemble all fifteen assets without
   publication. It tests the guide with an RC tag. Both rehearsal and stable
   validation require labgrid on the cover and coverage of the supported clients,
   platforms and attachment command.
2. After review and explicit authorization, a pushed `vX.Y.Z` tag on main
   history runs release.yml. The version must match Cargo.toml. Suffixes
   `-alpha.N`, `-beta.N` and `-rc.N` produce prereleases for positive N.
   Host builds target Ubuntu 24.04 x86-64 and ARM64, macOS Apple silicon
   and Windows x86-64. 3.7.0 was the last release with macOS Intel
   archives. Packages include third-party notices.
   The normal firmware, metadata and notices use the same tag and commit.
   Review [firmware qualification and distribution](firmware-management.md)
   before a release. Keep the guarded build local.
3. Assembly checks the exact asset set, manifest, hashes and generated
   site. The publisher checks the tag, attests artifacts and uploads into
   a draft before publishing. A rerun can resume a draft. The workflow
   refuses to overwrite an already published release.
4. On completion, pages.yml runs on main for the Pages environment. It
   checks out main, verifies the assets of the latest stable release,
   redraws illustrations and builds the versioned download links with
   `dev/release.py publish`. The same workflow runs when a push to main
   changes the guide, so the site is main's guide with the latest stable
   downloads. A failed deployment can be retried manually from main.
   Publication and Pages are separate jobs. Check both results.

The default macOS signature is ad hoc and Windows binaries are unsigned.
For provisioned builders, dev/release.py recognizes `TZNPROBE_SIGN_IDENTITY`,
`TZNPROBE_NOTARY_PROFILE` and `TZNPROBE_CERT_SHA1`. No signing credentials
or notarization service are configured here.

## Local evidence and limits

- [x] Linux x86-64 Rust tests, format and Clippy. Windows GNU target
  type checking and Clippy included both applications. Windows MSVC,
  interactive console, a real COM pair, macOS and Linux ARM64 still
  need their native checks. Hosted publication was not exercised.
- [x] Synthetic TLS and physical Pico W 2.0.0 internal loopback via USB
  and Wi-Fi. pySerial 3.5 and labgrid 26.1 exchanged binary data. Miniterm
  and gensio echoed text. The native terminal, monitor, writer exclusion,
  virtual port reopen, picocom, tio, Minicom and detach passed on both links.
- [x] Extracted Linux archives passed GUI startup and synthetic client
  tests. Desktop input under Xvfb reached USB UART0 and Wi-Fi UART1 on
  the board with matching transmit and receive counters. No external
  target, new pairing, flash or firmware 2.0.1 hardware test.
- [x] Release fixtures test version rejection, unexpected files, checksums,
  guide gating and generated links. The new guide features labgrid on the
  cover. Its pytest example passed with the simulated TLS probe.
- [x] Claude Fable 5.2 reviewed the shared core twice and the apps and
  release workflow twice. Corrections include monitor isolation, lease
  locking and stale records, recovery keys, Windows console handling and
  GUI dependencies, split-pane focus, bounded smoke tests, verification
  before attestation and deployment via the default branch. Further
  verification used local builds and tests.
- [x] First public release review of the new guide, design and packaging
  by Claude Fable 5.2, two passes. The second reviewed the native Windows
  Perl selection after Git Bash failed to configure OpenSSL. Reproduced ambiguous CLI archive matches
  and low text selection contrast. The generated guide now uses exact
  filenames. Added tests of archive references, font hashes, first frame
  and text selection. Checked both themes under Xvfb. The macOS install
  creates the destination directory and the app bundle retains notices.
  Rehearsal on main exercises the full guide check before tagging.

## Programmable session qualification for 3.2

The background worker opens the same Options and Session as a terminal.
Only its explicit v1 lease accepts scripted sends. A request uses a bounded
frame and is acknowledged after transport write completion. The combined
send and expect operation subscribes before the next receive loop. Independent
clients may send between responses. There is no automatic retry. A timeout
can leave the outcome unknown. Protect the per-user profile directory and
restrict Windows ACLs to the current user. Anyone running as that user can
control these sessions.

RX recording uses a bounded queue and one SQLite writer thread per recording.
Sequence numbers are database-wide. Pause and resume boundaries use the host
clock. Avoid changing it during capture. Overflow counts appear on later
blocks. Pinning exempts data from the retention budget. SQLite files may
retain allocated space. Concurrent pruning can interrupt a binary replay
after partial output. Check the exit status before using it.

Local Linux checks passed for both USB and Wi-Fi on a paired RP2040 Pico W
running normal firmware 2.1.0. Internal UART loopback covered binary sends,
expect after five timeouts, six combined exchanges, private mode, writer
exclusion, virtual port reopening and the client suite. No wired DUT was
tested. Both UARTs returned idle with Wi-Fi online. The guarded build left
16,608 bytes of static RAM headroom. A future control role needs measured
TLS heap and stack margins before a device trial.

Claude Fable 5.2 reviewed recording, session IPC and release packaging once
each. Corrections included SQLite contention and stale metadata, explicit
worker protocol selection, subscriber capacity and rejection handling,
and pinned source verification. Port writes already use write_all. The
legacy monitor receives no acknowledgement bytes.

## Agent integration qualification for 3.3

The official Rust MCP SDK handles stdio framing and discovery. The server
shares the scoped connection path with scripted sessions. It has no shell,
pairing, firmware or approval tool. A separate operator CLI or desktop window
handles local decisions. A client with a shell has the access of its OS
account. Use a restricted account or the agent's sandbox when appropriate.
The approval database is private to the account. It stores escaped previews
until decision, cancellation or expiry cleanup. Audit entries include a
payload digest. Filtered text can still contain secrets, especially across
page boundaries. The current policy is intended for trusted local peers.

Run dev/agent_check.py with the built CLI on PATH for synthetic stdio
checks. The release interoperability job runs the same test against the
synthetic TLS echo endpoint and replaces the worker while consent is pending.
Four-platform CI builds both apps. External client compatibility requires
a separate test with the installed clients and disposable homes.

Linux preview, registration, configuration readback and removal passed with
Claude Code, Codex, Pi, Command Code, Cline and Hermes. Hermes used a Python
3.14 editable install and needed network for first-run bootstrap. Pi reported
three tools. Live Claude Code and Codex tests used isolated synthetic data,
subscription credentials and only two MCP read tools. Both retrieved the
expected phrases without the planted secret. Codex needed explicit client
approval of the two tools for its noninteractive test. No external client
registration was tested on Windows or macOS.

Claude Fable 5.2 completed two passes. Corrections cover the OS account
boundary, typed decisions, cancellation, scope including write bytes,
client process handling, independent GUI polling and masking. The second
pass found no blockers. Uncertain exchanges now revoke connection grants.

## Target analysis for 3.4

The core takes installed schema 1 target descriptions. They are bounded TOML
files containing literal marker sets. Profile alias and UART must match the
recording. Line rate, wiring and fixture flags describe expected hardware
and never configure the board. The MCP service accepts names alone and
binds consent to a digest of the parsed descriptions. Marker matches share
operator-defined text and host receive timings. Avoid sensitive strings.

The CLI and GUI use 256 events per report. MCP uses 32. A page can also end
after 32768 blocks or approximately 8 MiB. Use cursor and next_skip together
to resume within dense blocks. A resumed page includes lookbehind to match
a split marker. It starts a new segmentation context. Boot zero means no
start was observed in this segment. Compare uses the last observed boot on
each page. Correlation deltas are UART B input argument time minus UART A
input argument time in microseconds, independent of UART numbering.
Timestamps reflect host buffering. Correlation rejects backward clock steps.

Claude Fable 5.2 pass one identified content-based approval, cursor overlap,
dense pages and correlation direction. Regression checks include 320 markers
in one block, split banners, clock steps, missing bytes, baseline comparison,
a synthetic 60 ms delay, a 10 ms two-UART offset and bounded watch timeout.
These are synthetic timing fixtures. No electrical timing is inferred.

### Assistant qualification, 3.5

One Claude Fable 5.2 review. Reproduced missing ACP arguments, added
credential source and process access to both previews, escaped UART tags,
labelled source ranges, rejected opaque permission requests and oversize
streaming responses, and checked the exact redirect path. ACP SDK 5.9
uses ChildGuard on drop, including process groups on Unix. The 120 s
deadline does not guarantee cleanup of detached grandchildren or abrupt
app exit. A closed panel can leave the bounded request running. Only run
trusted agents. Their environment and OS permissions are inherited.

Linux Xvfb smoke, Windows GNU cross-check, synthetic ACP and HTTP,
and serial client checks passed. The loopback llama.cpp CPU test used
synthetic data. Qwen2.5 0.5B missed a simple extraction. The 1.5B
variant returned the expected word after line numbering. Neither is
qualified to control hardware. Cloud account billing, ACP vendor agents
and provider-specific model availability have no live coverage here.

### Workflows, 3.6

The CLI, GUI and MCP use the same bounded plan runner. Target selection,
baud and fixture flags come from installed descriptions. Descriptions
cannot grant permission. A plan cannot interpolate console output, execute
host code, loop or retry. A UART workflow uses a dedicated writer and the
ordinary recorder. A pulse alone does not acquire or disrupt a UART lease.
A reset can still interrupt the device under test. Review physical effects.
A positive acknowledgement reports acceptance, never a verified reboot.

Claude Fable 5.2 reviewed the shared host changes once. Added quiet
draining before sends and pulses, fault scanning during the drain, explicit
pulse outcomes, panel-close cancellation and failure evidence even on a
revocation error. The socket already bounds reads and writes to six seconds.
A stalled TLS fixture confirmed a single frame and unknown outcome.
Host name resolution still depends on the OS. Output in flight can arrive
late. Faults are detected on received bytes during waits and draining.
A late fault after the final step is outside the observation window.
The operator can explicitly allow identical repeats, including physical
actions. The preview calls this out. Use once for single-run consent.
A failed MCP workflow attempts to revoke its connection grants.

Linux GUI smoke, Windows GNU cross-check, 39 Rust tests, synthetic MCP
deny and once, per-role TLS, private RX, fault stop, same-block marker
matching, pytest and serial interoperability passed. No wired fixture.

### Release workflow after 3.7

The Intel macOS build is dropped: four platforms, eight archives, 13
assets. By the owner's decision the user guide does not mention Intel
Macs at all: `release.py` leaves `macos-x86_64` archives (`UNLISTED`)
out of the download table, also for 3.7.0 whose release still has them,
and the cover's button falls back to the plain download link on a Mac
that reports an x86 processor.

On Windows the 3.7.0 build job took about 25 minutes: lint in the debug
profile 8m35, of which the vendored OpenSSL source build (nmake, one
thread) is about 7.5, the debug test build 1m39, then the release build
10m25 with OpenSSL again. Lint and tests now run in a `test` job beside
`build`, which only builds, smoke tests and packages; `assemble` needs
both. A platform takes the longer job instead of the sum, every OS
keeps debug-profile lint and tests, and release binaries stay clean
builds without a cache.

Rehearsal 50808629284 (manual dispatch from a branch, nothing
published) passed and assembled 13 files. The whole run took 15 minutes
against 28 for the 3.7.0 publication. Windows: build 14 minutes, test
11, in parallel, against 25m44 before. Linux and macOS jobs took 3 to 5
minutes each.

Claude Fable 5.2 (`claude-fable-5-2`) reviewed the first version once
(release-profile lint and tests on Windows and macOS in one job): no
blocking defect, but it loses debug assertions on platform code and the
saving was uncertain with thin LTO per test binary. Its recommendation
of two jobs was adopted. Its wording for Intel Mac users was later
removed from the guide, as above.

### Parallel OpenSSL build on Windows

The vendored OpenSSL was the slow part on Windows because `openssl-src`
runs `nmake`, one compiler at a time. It asks the `cc` crate for
`nmake.exe`, and inside a Visual Studio developer environment
(`VCINSTALLDIR` set, x64 target) `cc` takes the first one on `PATH`.
`dev/windows_build_env.ps1` loads that environment into the step, puts
jom 1.1.7 (Qt's parallel nmake) first on `PATH` under that name and sets
`CL=/FS` for the shared `.pdb`. The Windows cargo steps of `test` and
`build` dot-source it and run in PowerShell, not Git Bash, whose
`link.exe` would otherwise come before the MSVC one. The script stops
the build if `nmake.exe`, `cl.exe`, `link.exe` or `lib.exe` resolve
anywhere else, so there is no silent return to `nmake`.

jom is a build tool only and nothing of it is linked. It is downloaded
from `download.qt.io/official_releases/jom/` and checked against a
SHA-256 in the script, taken from the `.sha256` file Qt publishes beside
the archive and matched against the download. The provenance
attestation does not list it; the pinned hash is the control. If the
download host is down, a release run fails at that step and can be
rerun. A bump of `openssl-src`, `cc` or `find-msvc-tools` can change the
lookup: the script's checks or a slower Windows job would show it.

Rehearsals 50856176335 and 50858574411 (manual dispatch from a branch,
nothing published) passed with 13 files assembled. Windows build 10m21
and test 8m51 in the second, against 14 and 11 minutes with `nmake`;
the whole run under 11 minutes against 15. A separate Windows job
confirmed that a failing command still fails the PowerShell step and
stops it there. Not checked: a byte comparison of the Windows binaries
against an `nmake` build; the toolset now comes from `vcvars64.bat`
defaults instead of the registry lookup.

Claude Fable 5.2 (`claude-fable-5-2`) reviewed the change once: no
blocking defect. Addressed: PowerShell version check for fail-fast,
tool resolution checks, download retries, the hash origin recorded
here. Left as is: a second download source and a per-step timeout (the
jobs keep their 45-minute limit).

### Published AI milestones

| Release | Rehearsal | Publication | Pages |
| --- | --- | --- | --- |
| 3.2.0 | 50629292814 | 50645270905 | 50647900722 |
| 3.3.0 | 50680720741 | 50683405615 | 50685601418 |
| 3.4.0 | 50685870143 | 50689161706 | 50691672698 |
| 3.5.0 | 50691958502 | 50693898002 | 50695838646 |
| 3.6.0 | 50699740100 | 50701825909 | 50704760756 |
| 3.7.0 | 50798697866 | 50803343248 | 50807192604 |

Each stable tag passed all five platform builds, checksums, archive
inspection and provenance verification for all 15 assets. Each guide
matched its 11 deployed pages and all cover downloads. Downloaded Linux
x86-64 CLI and desktop tests included the firmware update check,
firmware download, USB dry run and synthetic serial clients. 3.3 added
MCP tests and 3.4 added target checks. The 3.4 rehearsal retried one
Linux runner after an unrelated APT feed returned HTTP 403. For 3.5,
the released CLI passed the assistant fixtures and the local 1.5B model
returned the expected word from synthetic data. None of these tests
used a real target transcript or wired external target.

For 3.6 the published 2.2.0 UF2 matched the normal image tested on the
[isolated Pico W](hardware.md#firmware-220-qualification-at-b6fe279)
byte for byte. The released desktop reported 2.2.0 current. The downloaded
Linux CLI passed online and offline flash dry runs, MCP permission and
session tests, assistant fixtures, target analysis, authenticated control
and workflow tests. No additional device flash or re-pair was needed.

3.7.0 is host-only and carries the firmware 2.2.0 files of v3.6.0; see
[firmware management](firmware-management.md). All 15 downloaded assets
passed the checksum list and have a provenance attestation for the tag
(looked up through the API; the local `gh` has no `attestation verify`,
the workflow verified the carried files). The UF2 is byte-identical to
the 3.6.0 one. The downloaded Linux x86-64 CLI and the 3.6.0 CLI both
report the bench probe's firmware as current, the CLI passed a USB dry
run and the desktop app its smoke test. All 16 deployed pages, `llms.txt`
and the figures matched a fresh local build, and the cover links the 15
assets of v3.7.0.

## Desktop design-system pass after 3.6

The four tools added in 3.2 to 3.6 were floating windows opened from
buttons under "Connection", drawn with default egui controls. They are
now views of one side navigation with exactly one current item: Serial,
Recordings, Workflows, Coding agents, Ask and Firmware. Only
`crates/tznprobe-gui/src` changed. The core and agent crates, the CLI,
the firmware and the dependencies are untouched.

Rules the views follow. Keep them when adding one:

- One view per task, opened from the navigation. No floating windows.
  A modal is used only to confirm an action that cannot be undone.
- One primary button per view (`theme::primary`). Other actions use
  `theme::secondary` or a plain button. In Coding agents each waiting
  request carries its own "Allow once"; registration is primary only
  while nothing waits.
- Destructive actions (`Delete recording`, `Revoke access`) go through
  `theme::confirm`: the title is a question, the button repeats the verb
  and object, focus starts on Cancel, Escape or a click outside declines.
- Every state has a face: `theme::empty_state` when there is nothing,
  `theme::alert` for an error with what to do next, a labelled spinner
  while work runs, `theme::badge` for a status.
- No `{:?}` in text a user reads. Times are calendar dates in UTC, links
  are "USB" and "Wi-Fi", providers and agents have display names.
- Text an operator approves is shown as the shared crates produce it.
  The workflow review only indents the JSON; a test proves that no
  character outside whitespace changes.
- Decisions in Coding agents are queued in order behind the one-second
  list refresh. Before, a click during a refresh was lost. A failed
  decision or revoke keeps its own alert until the next action, and a
  revoke hides only grants older than itself, so a later grant to the
  same connection is listed again.
- A reviewed workflow is dropped when the link or Private session
  changes, so the run always matches what was reviewed.
- The navigation shows the number of waiting requests in every view.
  A firmware operation or a running workflow locks the navigation.

Checked on Linux under Xvfb with the isolated profile and the bench
Pico W on firmware 2.2.0 in internal self-test, USB only: every view in
both themes, a terminal session and its recording, boot analysis of a
recorded synthetic boot, a reviewed workflow run (2 steps passed), the
Ask review for a loopback provider without sending, a `read_recording`
request from a synthetic MCP client answered with "Allow for 1 hour",
the repeat covered by the grant, then revoke through the dialog with
keyboard only, and a new request and grant from the revoked connection.
`--smoke-test` now draws all six views without opening the history
store. Not checked:
Wi-Fi, pulses, a real model answer, a registered real agent, Windows
and macOS, a screen reader.

Independent review: Claude Fable 5.2 (`claude-fable-5-2`), print mode,
tools disabled, two passes, then stopped. Pass one read the whole diff
and found two blocking defects in the revoke bookkeeping (a later grant
to a revoked connection stayed hidden; a confirmed revoke could be
dropped while shown as done) plus eight smaller ones. Fixed: ordered
action queue, per-action outcome and alert, grants counted from
`granted` rows too, buttons held while a decision runs, reviewed
workflow bound to its link and privacy, secrets prompt kept for local
providers, registration notice and removal confirmation restored,
shell-quoted command, per-view scroll, oldest request first so a new one
moves no button. Dismissed with evidence: the badge does update in
other views, because the app repaints at least every 250 ms. Pass two
read the corrected approvals view and found no blocking defect; its
suggestion to hide a connection only once the revoke succeeds was
applied and rechecked live.

## Host 3.7: approvals that name the agent and list live grants

- [x] `Broker::grants()` returns the grants in force and `agent
  permissions` prints them under `grants`. The app lists exactly these
  under "Allowed without asking", with action, source and end time, so a
  grant revoked from the CLI disappears at the next refresh.
- [x] A connection stores the name its agent reports. Clients of the
  2026 protocol send `clientInfo` with every request and older ones in
  the handshake; both are read. The name is cut to 48 printable ASCII
  characters and labelled as self-reported everywhere. It lives in a
  new `agents` table, so a 3.6 binary sharing the database keeps
  working: `requests` and `grants` are unchanged.
- [x] `uart_exchange` requests read `Send N bytes: "…"` and `Wait up to
  N s for: "…"` instead of Rust `Option` debug text.
- [x] `Run::summary()` in the core states every fact of the JSON
  preview as numbered lines. The CLI prompt, the app review and the MCP
  request show it. `workflow run --preview` still prints the JSON, and
  the approval scope is still its hash, so scripts and grants are
  unaffected. Strings are quoted with escapes: text from a workflow
  cannot add a line or drive the terminal.
- [x] Times in the app are local, through chrono's `clock` feature.
  chrono was already in Cargo.lock through another dependency.
- [x] Sharing and pairing left the Serial sidebar for two views, Serial
  apps and Wi-Fi. The navigation has eight entries.
- [x] The guide describes this layout and ships with the release.

- [x] `dev/workflow_check.py` reads the pytest example from
  `user-docs/workflows.html`. The 3.6 guide restructure moved it there,
  which would have failed the release interoperability job.

Over MCP the 4096-byte preview limit now applies to the summary instead
of the JSON, so a plan near the limit can differ from 3.6.

Independent review: Claude Fable 5.2 (`claude-fable-5-2`), one pass, on
the diff of the core, agents and CLI crates and the chrono dependency.
No blocking defect. Checked against the code and found already safe:
target and alias are `valid_name`, the stated byte count is what is
written, a grant lasts one hour, an ACP connection has its own ID.
Addressed: a name is kept while its connection has requests or grants,
names are limited to letters, digits, space, dot, underscore and hyphen
and quoted in the prompt, an exchange without send or expect states
what it reads, the `agents` insert names its columns, one helper gives
the fixture pin with both pins tested, up to 1000 grants are listed.

Evidence on Linux with the bench Pico W, firmware 2.2.0, nothing wired:
a Claude Code 2.1 session listed recordings and read one after a
terminal approval that showed `claude-code`; a handshake-style client
showed its name too; grant, repeat, revoke and a new request in the app;
a private scripted session and an app terminal over Wi-Fi on internal
loopback with the existing key folder, no pairing; workflow review and
run over USB. Not run: pulses, a wired target, a model answer, Windows
and macOS, a screen reader. The radio had stalled after about eleven
hours of the earlier USB tests (`wifi=stalled`, the WHD driver repeating
`failed to allocate a packet buffer for IOVA` on the console). The
documented `reboot` brought it back online; the guide now quotes the
message under the known issue.

## Guide and bench round for 4.0

The user guide covers both boards, and `pages.yml` publishes it only once
the latest stable release is at least v4.0.0.

- [x] Fixed first with a failing test: the desktop app computed fixture
  pins as `2 + 8 * uart`, which is only right on the Pico W. On the
  ESP32-S3 the output rows, the fixture settings and the review named the
  wrong pins. They now use `Profile::pins`. Read back in the app on both
  boards: Pico W UART1 is 12, 13, 10, 11 and S3 UART2 is 2, 21, 12, 1 for
  supply, strap, reset and button.
- [x] Firmware 3.0.0 at `2a418805bdcd`, Linux, nothing wired. On each board
  the guarded image booted and returned to ROM by itself before the normal
  image was installed. Dry runs changed nothing, and each board refused
  the other board's image.
- [x] S3: `firmware bootsel` entered ROM and the CLI installed and verified
  the image over native USB. The existing pairing was kept.
- [x] Pico W: published 2.3.0 was installed with the published 3.8.1 app,
  then updated to 3.0.0 with the 4.0 CLI. The pairing made earlier still
  worked over Wi-Fi.
- [x] Internal loopback through `terminal`, `attach` and `tunnel`, over USB
  and Wi-Fi, with all UARTs of each board in use at the same time.
- [x] S3 UART2 target control, unwired: configure, cold boot recipe, supply
  off, refusal over Wi-Fi without `--wireless`, clear.
- [x] `./probe test`, `./probe check`, workspace format, Clippy and tests,
  `client_check.py`, `control_check.py`, and a site preview with
  placeholder archives.

Not run: a wired target, fixture or supply, the S3 on Windows or macOS, the
S3 LED by eye, new pairing, and downloads from a published 4.0 release.

Independent review: Claude Fable 5.2 (`claude-fable-5-2`), one pass, tools
disabled, on the app fix, the publishing gate and the guide's safety text.
No wrong pin and no gate defect. Addressed: probe buttons do interrupt the
target, the S3 install is marked as tested on Linux only, the USB ID
limit applies to every firmware version, version qualifiers for older Pico W
pairings, unchecked LED colors. Its question about S3 power-up led to
the datasheet's table 2-2: every S3 fixture pin except GPIO21 is driven low
for about 60 us at power-up, now a warning in the guide and unmeasured
here. Not a defect: `pin_names` cannot fail, `Controller::open` rejects a
UART the board does not have. "Recovery mode" for the probe follows the
apps' own labels, and the control page separates it from target recovery.

### Published 4.0.0

Commit cc46d71 passed [rehearsal](https://github.com/leograba/uart-debug-probe/actions/runs/52725830283)
and [publication](https://github.com/leograba/uart-debug-probe/actions/runs/52727781871).
The downloaded release and rehearsal each passed checksum, archive membership
and firmware revision checks across 15 files. The live guide linked all 13
manifest entries and displayed the evaluation warning. The released Linux
x86-64 CLI downloaded a byte-identical image for each connected probe.
This verifies downloads, not a physical target or native Windows/macOS USB.

## Guide round for the 4.1 probe capture

The guide calls the on-device recorder "probe capture" and keeps
"recording" for the history on the host. `pages.yml` now needs v4.1.0.

Checked on Linux with the unwired bench S3, firmware 3.1.0 (4807d52),
CLI 4.1.0 and internal loopback, UART C:

- A `--private` terminal's bytes landed in an armed capture. The export
  ended at the last trigger byte and the text after it was absent.
- `capture start --baud 57600` was accepted and ignored. The UART kept
  9600 baud from the previous, closed terminal.
- While armed, `reboot` answered busy, `loopback on` failed with -16, and
  start and export were refused. Start was also refused while frozen.
  An existing file was not overwritten and `--via wifi` was refused.
- 262,295 bytes sent at 115200 baud came back identical in the export,
  which took 7.1 s. A full buffer is estimated from that at half a minute.
- Bursts sent at 95% of line rate made the terminal exit with `USB
  backpressure timeout` at 115200, 230400, 460800 and 921600 baud, with
  and without a capture armed. The recorder is not the cause. Captures
  stayed armed with `lost=0`, but only a few KiB crossed at the higher
  rates, so capture above 115200 baud is not qualified. Staging is 1 KiB
  and drains about every 10 ms: continuous 921600 baud fills it in 11 ms.

All channels were cleared and returned to 115200 baud and live mode.

Open points from reading the code, not tested:

- A break, framing or parity error freezes a capture with `lost=1`.
  A target that is power cycled may pull RX low and end an armed capture
  before its boot is recorded. Check this with a wired target first.
- `capture start` accepts `--baud` and `--format` without a warning.
- The host's busy message does not name an armed capture. `sessions` does
  not show it either.
