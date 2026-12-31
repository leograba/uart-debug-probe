# User guide website

A static site for people who use tznprobe: the probe and its two apps. Developer notes are in
[`docs-dev/`](../docs-dev/). There is no build step and no dependency. The
pages work from the file system, from any static host and offline. The only
external request is for the Inter and Roboto Mono fonts. Without them the
system fonts apply.

```sh
python3 -m http.server --directory user-docs 8000   # then open http://localhost:8000
```

The guide is published at <https://leograba.github.io/uart-debug-probe/>
from `main`, with the downloads of the latest stable release. A push to
`main` that changes this folder, a successful tag build, or a manual run
starts [`pages.yml`](../.github/workflows/pages.yml). It checks out
`main`, redraws the figures and runs `dev/release.py publish`, which
checks the links and publishes the pages and `assets/`. A prerelease does
not change the site. This file and `tools/` are not published. The site
lives under `/uart-debug-probe/`, so keep every link relative.

A merged change is live within minutes, and readers have the latest
release, not `main`. Land guide text for an unreleased feature with its
release or after it. For a guide that must wait, raise the minimum
release in `pages.yml`: it is `v4.1.0`, so nothing is published from
`main` until 4.1 is the latest stable release. The site stays on the 4.0
guide until then, and corrections to that guide do not deploy either.

The publishing build edits the pages, so keep these in place:

- `<p class="meta">` in every sidebar. The build puts a link to that
  version's downloads in front of it.
- `</article>` on `index.html`. The build inserts
  `<section id="release-downloads">` before it, which is why the cover's
  pager and footer sit after the article. `assets/site.css` styles it.
- `<!-- release-download -->` and `<!-- release-download-note -->` in the
  cover's band. The build puts the download button and the line under it
  there. `assets/site.js` then points the button at the desktop app for
  the reader's system, using the `data-tool` and `data-platform`
  attributes of the links in the downloads table.
- Keep the literal `-VERSION-` between the tool and platform in archive
  names on the installation and serial apps pages. The build substitutes
  the tag so commands work even when both archives are in the same folder.
- `llms.txt`, a plain index of the guide for coding agents, served at the
  site root. It must link every page: the tests compare the two lists.
- The list under "Moved from this page" on `automation.html`. Its item
  ids (`agents`, `analysis`, `workflow`, `pulse`, `programmable`, `ask`)
  were section anchors in the guide published with 3.3 to 3.6.
- The evaluation notice in `get-started.html#evaluation` repeats
  `crates/tznprobe-firmware/FIRMWARE-EVALUATION.txt` word for word, with
  the pid.codes link, ahead of every installation step. The tests check
  it. Change the text there first, and only with the owner's approval.
- The cover must name tznprobe and labgrid, and the guide must cover
  pySerial, Miniterm, gensio, Linux, macOS, Windows and `tznprobe attach`.
  A stable release fails without them.

The same manifest supplies the optional Pico W download row. Only a
normal firmware metadata object with all three files enables those links.
Keep the source build anchor for older, host-only releases. The build
also links `get-started.html#flash` from the firmware download.

Preview the result of the build, with a release manifest in `dist/`, using
`python3 dev/release.py preview TAG`.

| Path | Contents |
| --- | --- |
| `index.html` and the other pages | Hand-edited HTML. Each page repeats the same sidebar. `index.html` is the cover. |
| `assets/site.css`, `assets/site.js` | Styles, the optional copy buttons, the "On this page" list, the links to copy beside headings and the cover's download button targeting. Pages read fine without JavaScript. |
| `llms.txt` | The index for agents: one line per page and the rules an agent should follow. Update it when a page is added or its scope changes. |
| `assets/img/*.svg` | Generated illustrations. Do not edit them by hand. |
| `tools/illustrations.py` | Draws every illustration with one palette and one outline per board. |

## Editing

- Describe the firmware and apps on this branch. Take command output,
  counters and limits from `app/src/` and `crates/`, and state what has
  been tested. [`docs-dev/tznprobe.md`](../docs-dev/tznprobe.md) records the evidence.
- The apps' commands, messages and defaults come from
  `crates/tznprobe-cli/src/main.rs` and `crates/tznprobe-core/`. The
  desktop app figure follows `crates/tznprobe-gui/`: redraw it when the
  window changes. `./probe` and the browser terminal are developer tools
  and stay out of the guide, except for building and flashing.
- Use made-up names in examples: `bench`, serial `0123456789abcdef` for a
  Pico W and `0123456789ab` for an ESP32-S3,
  `probe-example.local`, `Example SSID`, target `linux-board`, and
  invented recording and request IDs.
- Say which board a pin, port or button belongs to. ESP32-S3 pins come from
  `Profile::pins` in `crates/tznprobe-core/src/profiles.rs`, its LED and USB
  interfaces from `app/platform/esp32s3/`, and its limits from
  [`docs-dev/esp32s3.md`](../docs-dev/esp32s3.md). The header order in the
  pinout is Espressif's ESP32-S3-DevKitC-1. The apps print its pins as `GPn`.
- Recordings, agents, the assistant, targets and workflows follow
  `crates/tznprobe-core/src/{history,analysis,workflow,automation}.rs`,
  `crates/tznprobe-agents/` and the matching files in `tznprobe-cli`. Say
  on each page what stays local and what a step shares, keep the limits
  of approvals and filtering visible, and never suggest retrying a write
  or a pulse.
- Probe capture (`recordings.html#probe`) follows
  `crates/tznprobe-cli/src/capture.rs`, `app/src/capture.c` and
  [`docs-dev/onboard-capture.md`](../docs-dev/onboard-capture.md). Call it
  "probe capture": "recording" is the history on the computer. Keep the
  warning that a private session does not stop it. The example probe is
  `bench-s3`.
- Target control and lab workers follow `crates/tznprobe-core/src/control.rs`,
  `crates/tznprobe-cli/src/{control,serve,lab}.rs` and `app/src/fixture.c`.
  Keep supply apart from power button, target recovery apart from the
  probe's BOOTSEL, and applied levels apart from measurements. Make no
  wired claim, keep the warning for the isolated worker port ahead of its
  command, and keep the carrier page a concept with a voluntary feedback
  link. `control.html#recipe` and `#status` were linked from the guide
  published with 3.8.0: keep those ids.
- The LED figures take their timings from `app/src/indicator.c`. Update both together.
- The Wi-Fi page follows `app/src/wireless.c` for states and
  `crates/tznprobe-core/src/profiles.rs` for pairing, import and keys.
- The sidebar is one `<ol>` with `<li class="group">` labels between the
  groups: Set up, Serial, AI, Automate, Reference. When adding or renaming
  a page, update the sidebar in every page, the pager links and `llms.txt`. `./probe test` fails on broken links, missing anchors,
  missing images and sidebars that differ.
- Give every `h2` and `h3` an `id`, except in a card, which is a link
  already. Start a step's id with its section's, such as `labgrid-install`.
  Readers copy these links, so keep an id when the heading's text changes.
  `assets/site.js` builds the "On this page" list from them, without the
  steps. `./probe test` fails on a missing or repeated id.
- To change a figure, edit `tools/illustrations.py` and regenerate. Check
  the result in light and dark mode. Colors follow `prefers-color-scheme`,
  and `assets/site.css` uses the same palette.
  The publishing workflow redraws every figure before it deploys. Commit
  the regenerated files anyway: a clone reads the committed ones.
- The look follows Leo's Unofficial Torizon Design System. In
  `assets/site.css`, style with its semantic tokens (`--color-text-*`,
  `--color-bg-*`, `--color-status-*`), not raw colors. Figures may use the
  ramps directly. Use sentence case, and do not add the Torizon logo: the
  probe is not a Torizon product.

```sh
python3 user-docs/tools/illustrations.py
```
