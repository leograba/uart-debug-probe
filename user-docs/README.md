# User guide website

A static site for people who use the probe. Developer notes are in
[`docs-dev/`](../docs-dev/). There is no build step and no dependency. The
pages work from the file system, from any static host and offline. The only
external request is for the Inter and Roboto Mono fonts. Without them the
system fonts apply.

```sh
python3 -m http.server --directory user-docs 8000   # then open http://localhost:8000
```

The guide is published at <https://leograba.github.io/uart-debug-probe/>.
A push to `main` that changes this folder runs
[`pages.yml`](../.github/workflows/pages.yml), which checks the links and
publishes the pages and `assets/`. This file and `tools/` are not published.
The site lives under `/uart-debug-probe/`, so keep every link relative.

| Path | Contents |
| --- | --- |
| `index.html` and the other pages | Hand-edited HTML. Each page repeats the same sidebar. `index.html` is the cover. |
| `assets/site.css`, `assets/site.js` | Styles and the optional copy button. Pages read fine without JavaScript. |
| `assets/img/*.svg` | Generated illustrations. Do not edit them by hand. |
| `tools/illustrations.py` | Draws every illustration with one palette and one Pico W outline. |

## Editing

- Describe the firmware on this branch. Take command output, counters and
  limits from `app/src/` and `dev/`, and state what has been tested.
- The LED figures take their timings from `app/src/indicator.c`. Update both together.
- The Wi-Fi page follows `app/src/wireless.c`, `dev/wireless.py` and
  `dev/terminal.py` for states, messages and options.
- When adding or renaming a page, update the sidebar in every page and the
  pager links. `./probe test` fails on broken links, missing anchors,
  missing images and sidebars that differ.
- To change a figure, edit `tools/illustrations.py` and regenerate. Check
  the result in light and dark mode. Colors follow `prefers-color-scheme`,
  and `assets/site.css` uses the same palette.
  The publishing workflow redraws every figure before it deploys, so the
  site always shows the generator's output. Commit the regenerated files
  anyway: a clone reads the committed ones.
- The look follows Leo's Unofficial Torizon Design System. In
  `assets/site.css`, style with its semantic tokens (`--color-text-*`,
  `--color-bg-*`, `--color-status-*`), not raw colors. Figures may use the
  ramps directly. Use sentence case, and do not add the Torizon logo: the
  probe is not a Torizon product.

```sh
python3 user-docs/tools/illustrations.py
```
