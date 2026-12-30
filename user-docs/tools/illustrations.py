#!/usr/bin/env python3
"""Generate the user-docs illustrations. Standard library only.

    python3 user-docs/tools/illustrations.py

Every figure shares one palette and one drawing per board, so edit them here and
regenerate instead of touching the SVG files. The colors are steps of the
Torizon design system ramps, as in assets/site.css, and follow the reader's
light or dark preference through the embedded stylesheet.
"""

from html import escape
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "assets/img"

STYLE = """
:root{--bg:#fff;--panel:#f2f2f2;--line:#ccc;--ink:#191919;--muted:#666;
--pcb:#1a7749;--pcb2:#085c36;--pad:#daa500;--hole:#533d00;--chip:#262626;
--metal:#b3b3b3;--metal2:#808080;--tgt:#01396a;--tgt2:#001f3f;
--tx:#a85800;--rx:#007b6e;--gnd:#4d4d4d;--usb:#333;--accent:#0173cb;
--ok:#1a7749;--bad:#cc3234;--jump:#754ad4;--led:#2c925e;--glow:#c7f1d5;--term:#191919;--termink:#f2f2f2}
@media (prefers-color-scheme:dark){:root{--bg:#191919;--panel:#262626;
--line:#4d4d4d;--ink:#f2f2f2;--muted:#b3b3b3;--pcb:#1a7749;--pcb2:#085c36;
--chip:#0d0d0d;--metal:#999;--metal2:#666;--tgt:#015599;--tgt2:#01396a;
--tx:#ff9e4f;--rx:#58c6b6;--gnd:#b3b3b3;--usb:#999;--accent:#4dacff;
--ok:#50cc89;--bad:#fa6c65;--jump:#9e7dfd;--led:#50cc89;--term:#0d0d0d}}
text{font-family:Inter,system-ui,-apple-system,"Segoe UI",sans-serif;
fill:var(--ink);font-size:14px}
.mono{font-family:"Roboto Mono",ui-monospace,SFMono-Regular,Menlo,monospace}
.b{font-weight:700}.s{font-size:12px}.xs{font-size:11px}.l{font-size:17px}
.muted{fill:var(--muted)}.white{fill:#fff}.dim{fill:#fff;opacity:.72}
.bg{fill:var(--bg)}.panel{fill:var(--panel);stroke:var(--line)}
.pcb{fill:var(--pcb)}.pcb2{fill:var(--pcb2)}.pad{fill:var(--pad)}.hole{fill:var(--hole)}
.chip{fill:var(--chip)}.metal{fill:var(--metal)}.metal2{fill:var(--metal2)}
.tgt{fill:var(--tgt)}.tgt2{fill:var(--tgt2)}.btn{fill:#f2f2f2;stroke:#808080}
.wire{fill:none;stroke-width:4.5;stroke-linecap:round;stroke-linejoin:round}
.casing{fill:none;stroke:var(--bg);stroke-width:10;stroke-linecap:round}
.thin{fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.dash{stroke-dasharray:5 6}
.s-tx{stroke:var(--tx)}.s-rx{stroke:var(--rx)}.s-gnd{stroke:var(--gnd)}
.s-usb{stroke:var(--usb)}.s-ink{stroke:var(--ink)}.s-muted{stroke:var(--muted)}
.s-line{stroke:var(--line)}.s-accent{stroke:var(--accent)}.s-jump{stroke:var(--jump)}.s-led{stroke:var(--led)}
.s-ok{stroke:var(--ok)}.s-bad{stroke:var(--bad)}
.f-tx{fill:var(--tx)}.f-rx{fill:var(--rx)}.f-gnd{fill:var(--gnd)}.f-usb{fill:var(--usb)}
.f-ink{fill:var(--ink)}.f-muted{fill:var(--muted)}.f-accent{fill:var(--accent)}
.f-jump{fill:var(--jump)}.f-led{fill:var(--led)}.glow{fill:var(--glow)}.f-ok{fill:var(--ok)}.f-bad{fill:var(--bad)}.f-line{fill:var(--line)}
.term{fill:var(--term)}.termink{fill:var(--termink)}.onpill{fill:var(--bg)}
"""

DEFS = "".join(
    f'<marker id="a-{c}" viewBox="0 0 10 10" refX="7.5" refY="5" markerWidth="5" '
    f'markerHeight="5" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" class="f-{c}"/>'
    "</marker>"
    for c in ("tx", "rx", "ink", "muted", "accent", "bad")
)

# Pico W outline in local units (6 px per mm), USB connector at the top.
BW, BH, PITCH, P0 = 126, 306, 15.24, 8.2
LEFT = "GP0 GP1 GND GP2 GP3 GP4 GP5 GND GP6 GP7 GP8 GP9 GND GP10 GP11 GP12 GP13 GND GP14 GP15"
RIGHT = (
    "GP16 GP17 GND GP18 GP19 GP20 GP21 GND GP22 RUN GP26 GP27 AGND GP28 ADC_VREF "
    "3V3(OUT) 3V3_EN GND VSYS VBUS"
)
NAMES = dict(enumerate(LEFT.split() + RIGHT.split(), start=1))
UART = {1: "tx", 2: "rx", 3: "gnd", 11: "tx", 12: "rx", 13: "gnd"}


def text(x, y, value, cls="", anchor="start"):
    return (
        f'<text x="{x:.1f}" y="{y:.1f}" class="{cls}" text-anchor="{anchor}">{escape(value)}</text>'
    )


def rect(x, y, w, h, cls, rx=0, extra=""):
    return (
        f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{rx}" '
        f'class="{cls}" {extra}/>'
    )


def path(d, cls, extra=""):
    return f'<path d="{d}" class="{cls}" {extra}/>'


def wire(d, color):
    return path(d, "casing") + path(d, f"wire s-{color}")


def pill(x, y, value, color, anchor="start", size=12):
    """Filled label centered vertically on y. Returns (svg, far edge x)."""
    width = len(value) * size * 0.6 + 18
    left = {"start": x, "end": x - width, "middle": x - width / 2}[anchor]
    svg = rect(left, y - 11, width, 22, f"f-{color}", 11) + text(
        left + width / 2, y + size * 0.36, value, "onpill b s", "middle"
    )
    return svg, (left if anchor == "end" else left + width)


def badge(x, y, value, color="accent"):
    return f'<circle cx="{x}" cy="{y}" r="15" class="f-{color}"/>' + text(
        x, y + 5.5, value, "onpill b l", "middle"
    )


def mark(x, y, good):
    """Round check or cross badge."""
    shape = "M-6 0 -2 5 7-5" if good else "M-5-5 5 5M5-5-5 5"
    return (
        f'<g transform="translate({x} {y})"><circle r="14" class="f-{"ok" if good else "bad"}"/>'
        f'<path d="{shape}" fill="none" stroke="var(--bg)" stroke-width="3" '
        'stroke-linecap="round" stroke-linejoin="round"/></g>'
    )


def pin(n, x=0, y=0, s=1):
    """Pad center of physical pin n for a board placed at x, y with scale s."""
    local = (7, P0 + PITCH * (n - 1)) if n <= 20 else (BW - 7, P0 + PITCH * (40 - n))
    return x + s * local[0], y + s * local[1]


def board(x, y, s=1, highlight=UART, bootsel=False, clip=None, led=False):
    """Top view of the Pico W. clip limits the visible local height. led lights the LED."""
    parts = [f'<g transform="translate({x} {y}) scale({s})">']
    if clip:
        name = f"clip{int(x)}{int(y)}"
        parts.append(
            f'<clipPath id="{name}"><rect x="-30" y="-30" width="{BW + 60}" '
            f'height="{clip + 30}"/></clipPath><g clip-path="url(#{name})">'
        )
    parts.append(rect(0, 0, BW, BH, "pcb", 8))
    for cx, cy in ((29, 12), (97, 12), (29, 294), (97, 294)):
        parts.append(f'<circle cx="{cx}" cy="{cy}" r="6" class="pcb2"/>')
        parts.append(f'<circle cx="{cx}" cy="{cy}" r="3.6" class="bg"/>')
    for n in range(1, 41):
        cx, cy = pin(n)
        cls = f"f-{highlight[n]}" if n in highlight else "pad"
        parts.append(rect(cx - 7, cy - 5, 14, 10, cls, 2))
        parts.append(f'<circle cx="{cx}" cy="{cy}" r="2.4" class="hole"/>')
    # USB connector, LED, BOOTSEL, flash, RP2040 and the wireless module.
    parts.append(rect(39, -8, 48, 38, "metal", 3) + rect(45, -8, 36, 6, "metal2", 2))
    if led:
        parts.append('<circle cx="24" cy="30" r="15" class="glow" opacity=".35"/>')
        parts.append('<circle cx="24" cy="30" r="9" class="glow" opacity=".6"/>')
    parts.append(rect(19, 27, 10, 6, "glow" if led else "pad", 1))
    parts.append(rect(22, 56, 28, 22, "btn", 3) + '<circle cx="36" cy="67" r="6" class="metal2"/>')
    parts.append(rect(62, 54, 30, 22, "chip", 2))
    parts.append(rect(42, 112, 44, 44, "chip", 3))
    parts.append(
        text(64, 137, "RP2040", "dim", "middle").replace("<text", '<text style="font-size:8px"')
    )
    parts.append(rect(34, 196, 58, 66, "metal", 3) + rect(38, 200, 50, 58, "metal2", 2))
    parts.append(path("M40 284h10v-9h10v9h10v-9h10v9h8", "thin", 'stroke="var(--pad)"'))
    if bootsel:
        parts.append(
            '<circle cx="36" cy="67" r="20" class="thin s-accent" style="stroke-width:3"/>'
        )
    if clip:
        parts.append("</g>")
        parts.append(path(f"M-6 {clip}H{BW + 6}", "thin s-muted dash"))
    parts.append("</g>")
    return "".join(parts)


def target(x, y, title, order, pitch, first):
    """Target board with a three-pin header on its right edge.

    order names the header pins top to bottom. Returns svg and pin positions.
    """
    w, h = 220, first - y + 2 * pitch + 34
    parts = [rect(x, y, w, h, "tgt", 10)]
    parts.append(rect(x + 22, y + h - 62, 44, 44, "tgt2", 4))
    parts.append(rect(x + 80, y + h - 40, 26, 14, "tgt2", 2))
    parts.append(text(x + 20, y + 30, title, "white b"))
    parts.append(text(x + 20, y + 49, "3.3 V UART", "dim s"))
    pins = {}
    for i, name in enumerate(order):
        cy = first + i * pitch
        parts.append(rect(x + w - 16, cy - 6, 16, 12, "pad", 2))
        parts.append(f'<circle cx="{x + w - 8}" cy="{cy}" r="2.6" class="hole"/>')
        parts.append(text(x + w - 24, cy + 4.5, name, "white b s", "end"))
        pins[name] = (x + w, cy)
    return "".join(parts), pins


def laptop(x, y):
    parts = [rect(x, y, 260, 168, "f-usb", 10), rect(x + 10, y + 10, 240, 148, "term", 4)]
    parts.append(path(f"M{x - 22} {y + 168}h304l-14 18h-276z", "f-muted"))
    rows = (("console", "muted"), ("UART0", "accent"), ("UART1", "accent"))
    parts.append(text(x + 24, y + 38, "$ tznprobe list", "termink mono s"))
    for i, (name, color) in enumerate(rows):
        cy = y + 68 + i * 28
        parts.append(f'<circle cx="{x + 30}" cy="{cy - 4}" r="5" class="f-{color}"/>')
        parts.append(text(x + 44, cy, f"/dev/ttyACM{i}", "termink mono s"))
        parts.append(text(x + 152, cy, name, "termink mono s b"))
    return "".join(parts)


def legend(x, y, rows):
    parts = []
    for i, (color, label) in enumerate(rows):
        cy = y + i * 26
        parts.append(path(f"M{x} {cy}h34", f"wire s-{color}"))
        parts.append(text(x + 46, cy + 5, label))
    return "".join(parts)


WIRES = (
    ("tx", "Probe TX → target RX"),
    ("rx", "Probe RX ← target TX"),
    ("gnd", "Ground ↔ ground (always connect)"),
)


def overview():
    bx, by = 417, 96
    parts = [text(480, 34, "One USB cable, three serial ports", "muted", "middle")]
    for n, (title, top) in enumerate((("Target A", 70), ("Target B", 222))):
        first = pin(1 + 10 * n, bx, by)[1]
        svg, pins = target(60, top, title, ("RX", "TX", "GND"), PITCH, first)
        parts.append(svg)
        for name, color, number in (("RX", "tx", 1), ("TX", "rx", 2), ("GND", "gnd", 3)):
            px, py = pin(number + 10 * n, bx, by)
            parts.append(wire(f"M{pins[name][0] + 4} {py}H{px - 8}", color))
        parts.append(pill(348, first - 20, f"UART{n}", "ink", "middle")[0])
    parts.append(wire("M480 62V56Q480 44 492 44H588Q600 44 600 56V262Q600 276 614 276H640", "usb"))
    parts.append(rect(467, 58, 26, 32, "f-usb", 4))
    parts.append(board(bx, by))
    parts.append(laptop(650, 104))
    parts.append(text(780, 318, "Your computer", "b", "middle"))
    parts.append(text(480, 430, "tznprobe (Pico W)", "b", "middle"))
    parts.append(legend(60, 372, WIRES))
    return 960, 450, parts


def pinout():
    s, bx, by = 1.6, 379, 62
    parts = [text(480, 34, "Top view, USB connector up", "muted", "middle")]
    parts.append(board(bx, by, s))
    roles = {
        1: "TX · to target RX",
        2: "RX · from target TX",
        3: "GND · to target GND",
        11: "TX · to target RX",
        12: "RX · from target TX",
        13: "GND · to target GND",
    }
    for n in range(1, 41):
        px, py = pin(n, bx, by, s)
        left = n <= 20
        strong = n in UART
        cls = "mono b" if strong else "mono muted s"
        edge = bx - 10 if left else bx + BW * s + 10
        step = -1 if left else 1
        anchor = "end" if left else "start"
        parts.append(text(edge, py + 4, str(n), "muted xs", anchor))
        parts.append(text(edge + step * 24, py + 4.5, NAMES[n], cls, anchor))
        if strong:
            svg, far = pill(edge - 74, py, roles[n], UART[n], "end")
            parts.append(svg)
    for label, first in (("UART0", 1), ("UART1", 11)):
        top, bottom = pin(first, bx, by, s)[1], pin(first + 2, bx, by, s)[1]
        parts.append(path(f"M122 {top - 10}h-8V{bottom + 10}h8", "thin s-muted"))
        parts.append(text(104, (top + bottom) / 2 + 6, label, "b l", "end"))
    return 960, 580, parts


def crossover():
    parts = [text(480, 40, "Transmit always meets receive", "muted", "middle")]
    rows = {"TX": 104, "RX": 164, "GND": 224}
    for x, title in ((110, "Probe"), (610, "Target")):
        parts.append(rect(x, 62, 240, 200, "panel", 12))
        parts.append(text(x + 120, 92 - 2, title, "b l", "middle"))
    for name, y in rows.items():
        color = name.lower()
        parts.append(pill(338, y + 14, name, color, "end")[0])
        parts.append(pill(622, y + 14, name, color)[0])
    parts.append(text(130, 122, "transmit pin", "muted s"))
    parts.append(text(130, 182, "receive pin", "muted s"))
    parts.append(text(130, 242, "any GND pin", "mono muted s"))
    for d, color in (
        ("M356 118C470 118 490 178 592 178", "tx"),
        ("M604 118C490 118 470 178 368 178", "rx"),
    ):
        parts.append(path(d, "casing"))
        parts.append(path(d, f"wire s-{color}", f'marker-end="url(#a-{color})"'))
    parts.append(wire("M356 238H604", "gnd"))
    return 960, 290, parts


def wiring(dual):
    s, bx, by = 1.5, 600, 50
    parts = []
    names = {"tx": "TX", "rx": "RX", "gnd": "GND"}
    for n in range(2 if dual else 1):
        base = 1 + 10 * n
        ys = [pin(base + i, bx, by, s)[1] for i in range(3)]
        svg, pins = target(
            70, ys[0] - 46, f"Target {'AB'[n]}", ("TX", "RX", "GND"), ys[1] - ys[0], ys[0]
        )
        parts.append(svg)
        starts = []
        for i, kind in enumerate(("tx", "rx", "gnd")):
            label = (
                f"{NAMES[base + i]} · {names[kind]}" if kind != "gnd" else f"GND · pin {base + i}"
            )
            svg, far = pill(bx - 6, ys[i], label, kind, "end")
            starts.append((svg, far))
        x0, x1 = 294, min(far for _, far in starts)
        mid = (x0 + x1) / 2
        parts.append(wire(f"M{bx} {ys[2]}H{x0}", "gnd"))
        parts.append(wire(f"M{bx} {ys[1]}H{x1}C{mid} {ys[1]} {mid} {ys[0]} {x0} {ys[0]}", "rx"))
        parts.append(wire(f"M{bx} {ys[0]}H{x1}C{mid} {ys[0]} {mid} {ys[1]} {x0} {ys[1]}", "tx"))
        parts.extend(svg for svg, _ in starts)
        parts.append(text(mid, ys[0] - 22, f"UART{n}", "b", "middle"))
    parts.append(board(bx, by, s, clip=None if dual else 118))
    if dual:
        parts.append(legend(70, 430, WIRES))
        return 960, 530, parts
    parts.append(legend(70, 196, WIRES))
    return 960, 270, parts


def voltage():
    cards = (
        (
            True,
            "3.3 V logic UART",
            "Connect directly",
            "3.3 V",
            "0 V",
            "M0 50h30v-34h30v34h30v-34h50v34h30v-34h30",
            "ok",
        ),
        (
            False,
            "5 V or 1.8 V logic",
            "Add a level shifter",
            "5 V",
            "0 V",
            "M0 50h30v-46h30v46h30v-46h50v46h30v-46h30",
            "bad",
        ),
        (
            False,
            "RS-232 port",
            "Add an RS-232 transceiver",
            "+V",
            "−V",
            "M0 4h30v52h30v-52h30v52h50v-52h30v52h30",
            "bad",
        ),
    )
    parts = []
    for i, (good, title, advice, high, low, wave, color) in enumerate(cards):
        x = 24 + i * 310
        parts.append(rect(x, 20, 292, 240, "panel", 14))
        parts.append(mark(x + 34, 54, good))
        parts.append(text(x + 60, 60, title, "b l"))
        parts.append(path(f"M{x + 62} 108v84", "thin s-line"))
        parts.append(
            path(f"M{x + 62} {150 if not good and i == 2 else 180}h210", "thin s-line dash")
        )
        parts.append(
            path(
                wave,
                f"thin s-{color}",
                f'transform="translate({x + 66} 120)" style="stroke-width:3"',
            )
        )
        parts.append(text(x + 54, 128, high, "muted xs", "end"))
        parts.append(text(x + 54, 180, low, "muted xs", "end"))
        parts.append(text(x + 146, 234, advice, "b" if good else "", "middle"))
    return 960, 280, parts


def bootsel():
    s = 1.4
    steps = ("Hold BOOTSEL", "Plug in USB, still holding", "RPI-RP2 appears, release")
    parts = []
    for i, caption in enumerate(steps):
        cx = 165 + i * 315
        parts.append(rect(cx - 145, 20, 290, 300, "panel", 14))
        parts.append(badge(cx - 112, 54, str(i + 1)))
        parts.append(text(cx, 296, caption, "b", "middle"))
        if i == 2:
            parts.append(rect(cx - 70, 112, 140, 96, "f-usb", 10))
            parts.append(rect(cx - 58, 124, 116, 50, "term", 4))
            parts.append(text(cx, 155, "RPI-RP2", "termink mono b", "middle"))
            parts.append(f'<circle cx="{cx + 50}" cy="191" r="5" class="f-accent"/>')
            parts.append(text(cx, 240, "USB drive", "muted s", "middle"))
            continue
        bx, by = cx - BW * s / 2, 110
        if i == 1:
            parts.append(wire(f"M{cx} 22V70", "usb"))
            parts.append(rect(cx - 19, 60, 38, 36, "f-usb", 4))
        parts.append(board(bx, by, s, highlight={}, bootsel=True, clip=104))
        hy = by + 67 * s
        svg, _ = pill(bx - 8, hy, "HOLD", "accent", "end")
        parts.append(svg)
    return 960, 340, parts


def interfaces():
    parts = [rect(50, 110, 230, 110, "pcb", 12)]
    parts.append(text(165, 158, "tznprobe", "white b", "middle"))
    parts.append(text(165, 180, "one USB device", "dim s", "middle"))
    rows = (
        ("Probe console", "00", "muted", "Management shell: status, counters, diagnostics"),
        ("Probe UART0", "02", "accent", "Bridge to GP0 (TX) and GP1 (RX)"),
        ("Probe UART1", "04", "accent", "Bridge to GP8 (TX) and GP9 (RX)"),
    )
    for i, (label, number, color, detail) in enumerate(rows):
        y = 24 + i * 98
        parts.append(path(f"M280 165C350 165 350 {y + 43} 420 {y + 43}", f"wire s-{color}"))
        parts.append(rect(420, y, 500, 86, "panel", 12))
        parts.append(text(444, y + 36, label, "mono b l"))
        parts.append(pill(896, y + 30, f"interface {number}", color, "end")[0])
        parts.append(text(444, y + 62, detail, "muted"))
    return 960, 330, parts


def dataflow():
    parts = [rect(230, 30, 500, 290, "panel", 14)]
    parts.append(text(480, 58, "Inside the probe, per UART", "muted", "middle"))
    parts.append(rect(30, 84, 150, 196, "f-usb", 10) + rect(40, 94, 130, 150, "term", 4))
    parts.append(text(105, 150, "serial", "termink mono", "middle"))
    parts.append(text(105, 172, "terminal", "termink mono", "middle"))
    parts.append(rect(780, 84, 150, 196, "tgt", 10) + rect(800, 216, 44, 44, "tgt2", 4))
    parts.append(text(800, 114, "Target", "white b"))
    lanes = (
        (128, "tx", "Full queue pauses USB reads. Nothing is dropped.", 5),
        (232, "rx", "A slow reader can overflow this queue. Watch the overflow counter.", 2),
    )
    for y, color, note, filled in lanes:
        for x, label in ((250, "USB"), (630, "UART")):
            parts.append(rect(x, y - 20, 80, 40, "bg", 8, 'stroke="var(--line)"'))
            parts.append(text(x + 40, y + 5, label, "b s", "middle"))
        for cell in range(8):
            on = cell < filled if color == "tx" else cell >= 8 - filled
            parts.append(
                rect(
                    388 + cell * 23,
                    y - 14,
                    20,
                    28,
                    f"f-{color}" if on else "bg",
                    3,
                    'stroke="var(--line)"',
                )
            )
        parts.append(text(480, y - 24, "2 KiB queue", "muted xs", "middle"))
        parts.append(text(480, y + 38, note, "muted xs", "middle"))
        segments = ((184, 246), (334, 384), (576, 626), (714, 776))
        for a, b in segments:
            d = f"M{a} {y}H{b}" if color == "tx" else f"M{b} {y}H{a}"
            parts.append(path(d, f"wire s-{color}", f'marker-end="url(#a-{color})"'))
    return 960, 340, parts


def session():
    parts = [text(40, 86, "DTR", "mono b"), text(40, 180, "Bridge", "mono b")]
    parts.extend(path(f"M{x} 40V214", "thin s-muted dash") for x in (250, 480, 710))
    parts.append(path("M110 100H250V56H710V100H920", "thin s-accent", 'style="stroke-width:3"'))
    parts.append(rect(110, 156, 140, 36, "panel", 8) + text(180, 179, "idle", "muted s", "middle"))
    parts.append(rect(250, 156, 460, 36, "f-accent", 8))
    parts.append(text(480, 179, "forwarding both directions", "onpill b s", "middle"))
    parts.append(rect(710, 156, 210, 36, "panel", 8) + text(815, 179, "idle", "muted s", "middle"))
    events = (
        (250, "1", "Open the port", "DTR rises, the session starts"),
        (480, "2", "Change baud or format", "Only this UART reconfigures"),
        (710, "3", "Close the port", "Pending bytes are discarded"),
    )
    for x, number, title, detail in events:
        parts.append(badge(x, 236, number))
        parts.append(text(x, 274, title, "b", "middle"))
        parts.append(text(x, 294, detail, "muted s", "middle"))
    return 960, 314, parts


def jumpers():
    s, bx, by = 1.2, 330, 40
    parts = [board(bx, by, s, highlight={1: "jump", 2: "jump", 11: "jump", 12: "jump"}, led=True)]
    for first, label in ((1, "GP0 ↔ GP1 · pins 1 and 2"), (11, "GP8 ↔ GP9 · pins 11 and 12")):
        (x, y0), (_, y1) = pin(first, bx, by, s), pin(first + 1, bx, by, s)
        r = (y1 - y0) / 2
        parts.append(path(f"M{x - 6} {y0}H{x - 46}a{r} {r} 0 0 0 0 {2 * r}H{x - 6}", "wire s-jump"))
        parts.append(pill(x - 70, (y0 + y1) / 2, label, "jump", "end")[0])
    parts.append(rect(560, 60, 370, 170, "term", 12))
    lines = (
        "uart:~$ loopback on",
        "loopback enabled",
        "UART0: UART Debug Probe Loopback",
        "UART1: UART Debug Probe Loopback",
    )
    for i, line in enumerate(lines):
        parts.append(text(582, 98 + i * 30, line, "termink mono s" + (" b" if i == 0 else "")))
    parts.append(mark(578, 290, False))
    parts.append(text(604, 286, "No target attached", "b"))
    parts.append(text(604, 306, "The probe transmits on both UARTs.", "muted s"))
    parts.append(mark(578, 356, True))
    parts.append(text(604, 352, "Fit jumpers with USB unplugged", "b"))
    parts.append(text(604, 372, "Remove them before wiring a target.", "muted s"))
    return 960, 430, parts


def modes():
    boxes = (
        (60, "internal", "selftest on", "UARTs looped inside the chip"),
        (370, "live", "default", "Bridges forward to the pins"),
        (680, "external", "loopback on", "Jumper test every 5 s, LED blinks"),
    )
    parts = []
    for x, name, how, detail in boxes:
        live = name == "live"
        parts.append(rect(x, 70, 220, 100, "f-accent" if live else "panel", 14))
        tone = "onpill" if live else ""
        parts.append(text(x + 110, 108, name, f"mono b l {tone}", "middle"))
        parts.append(text(x + 110, 132, how, f"mono s {tone}", "middle"))
        parts.append(text(x + 110, 152, detail, f"xs {tone or 'muted'}", "middle"))
    for a, b, on, off in (
        (370, 280, "selftest on", "selftest off"),
        (590, 680, "loopback on", "loopback off"),
    ):
        parts.append(path(f"M{a} 104H{b}", "thin s-ink", 'marker-end="url(#a-ink)"'))
        parts.append(path(f"M{b} 140H{a}", "thin s-ink", 'marker-end="url(#a-ink)"'))
        mid = (a + b) / 2
        parts.append(text(mid, 94, on, "mono xs", "middle"))
        parts.append(text(mid, 160, off, "mono xs", "middle"))
    parts.append(path("M170 176V214H790V176", "thin s-bad dash"))
    parts.append(mark(480, 214, False))
    parts.append(
        text(480, 252, "No direct switch. Turn the active diagnostic off first.", "muted", "middle")
    )
    parts.append(
        text(480, 40, "Closing the console or a USB reset also returns to live", "muted", "middle")
    )
    return 960, 274, parts


def led():
    s, bx, by = 1.6, 96, 84
    parts = [board(bx, by, s, highlight={}, clip=92, led=True)]
    lx, ly = bx + 24 * s, by + 30 * s
    parts.append(path(f"M{lx - 26} {ly}H{bx - 12}", "thin s-led"))
    parts.append(pill(bx - 12, ly, "LED", "led", "end")[0])
    parts.append(text(197, 268, "Next to the USB connector", "muted s", "middle"))
    # One cycle: on and off times in milliseconds, as in app/src/indicator.c.
    pattern = [(120, 120)] * 3 + [(350, 300)] * 2 + [(350, 900)]
    x0, scale, base, top = 400, 0.158, 196, 126
    x, edges = x0, [f"M{x0 - 24} {base}H{x0}"]
    for on, off in pattern:
        w = on * scale
        parts.append(rect(x, top, w, base - top, "f-led", 3, 'opacity=".28"'))
        edges.append(f"V{top}h{w:.1f}V{base}h{off * scale:.1f}")
        x += (on + off) * scale
    parts.append(path("".join(edges) + "h20", "thin s-led", 'style="stroke-width:3"'))
    parts.append(text(x0 - 34, top + 5, "on", "muted xs", "end"))
    parts.append(text(x0 - 34, base + 4, "off", "muted xs", "end"))
    short_end = x0 + 3 * 240 * scale
    long_end = short_end + (2 * 650 + 350) * scale
    for a, b, title, detail in (
        (x0, short_end - 120 * scale, "3 short flashes", "120 ms each"),
        (short_end, long_end, "3 long flashes", "350 ms each"),
        (long_end + 12, x - 4, "pause", "0.9 s"),
    ):
        parts.append(path(f"M{a} {base + 16}v8H{b}v-8", "thin s-muted"))
        parts.append(text((a + b) / 2, base + 46, title, "b s", "middle"))
        parts.append(text((a + b) / 2, base + 64, detail, "muted xs", "middle"))
    parts.append(
        text(
            (x0 + x) / 2,
            62,
            "Repeats about every 3.3 seconds while loopback is on",
            "muted",
            "middle",
        )
    )
    return 960, 300, parts


def wifi_overview():
    both = 'marker-start="url(#a-accent)" marker-end="url(#a-accent)"'
    parts = [
        text(480, 330, "Wi-Fi carries the UARTs. The console stays on USB.", "muted", "middle")
    ]
    parts.append(rect(30, 70, 290, 220, "panel", 12) + text(46, 100, "Your computer", "b"))
    for i, label in enumerate(("Terminal or desktop app", "Tunnel or virtual serial port")):
        y = 116 + i * 46
        parts.append(rect(46, y, 258, 36, "bg", 8, 'stroke="var(--line)"'))
        parts.append(text(60, y + 23, label, "s"))
    parts.append(pill(46, 232, "tznprobe", "accent")[0])
    parts.append(text(132, 236, "opens the session", "muted s"))
    parts.append(text(46, 272, "One private key per role", "muted s"))
    # Access point
    parts.append(path("M462 172V150M498 172V150", "thin s-usb", 'style="stroke-width:3"'))
    parts.append(rect(440, 170, 80, 26, "f-usb", 6))
    parts.append(path("M468 136a17 17 0 0 1 24 0M458 124a31 31 0 0 1 44 0", "thin s-accent"))
    for cx in (456, 468, 480):
        parts.append(f'<circle cx="{cx}" cy="183" r="3" class="f-accent"/>')
    parts.append(text(480, 224, "Your Wi-Fi network", "b", "middle"))
    parts.append(text(480, 244, "2.4 GHz, WPA2 Personal", "muted s", "middle"))
    bx, by, s = 700, 70, 0.8
    for a, b in ((328, 432), (528, 688)):
        parts.append(path(f"M{a} 183H{b}", "thin s-accent dash", both))
    parts.append(text(380, 170, "RFC 2217", "b s", "middle"))
    parts.append(text(380, 204, "inside TLS", "muted s", "middle"))
    parts.append(wire(f"M175 70V54H{bx + BW * s / 2:.0f}V{by - 8:.0f}", "usb"))
    parts.append(board(bx, by, s))
    for n in (0, 1):
        px, py = pin(1 + 10 * n, bx, by, s)
        parts.append(pill(px - 14, py + PITCH * s, f"UART{n}", "ink", "end")[0])
    parts.append(text(826, 170, "Probe", "b"))
    parts.append(text(826, 192, "Joins after", "muted s"))
    parts.append(text(826, 208, "USB pairing", "muted s"))
    parts.append(text(462, 76, "USB: pairing and the management console", "muted s", "middle"))
    return 960, 350, parts


def wifi_sessions():
    both = 'marker-start="url(#a-accent)" marker-end="url(#a-accent)"'
    parts = [text(480, 34, "Each UART has one writer and one read-only monitor", "muted", "middle")]
    boxes = (
        (60, "USB serial port", "Probe UART0", ""),
        (138, "Wi-Fi writer", "port 4000 · uart0.key", "mono"),
        (236, "Wi-Fi monitor", "port 4100 · monitor0.key", "mono"),
    )
    for y, title, detail, cls in boxes:
        parts.append(rect(40, y, 290, 64, "panel", 12))
        parts.append(text(60, y + 28, title, "b"))
        parts.append(text(60, y + 48, detail, f"muted s {cls}"))
    parts.append(rect(470, 60, 200, 240, "pcb", 12))
    parts.append(text(570, 92, "UART0", "white b", "middle"))
    for y, title, detail in (
        (110, "Writer", "first to open wins"),
        (216, "Monitor", "copy of target output"),
    ):
        parts.append(rect(490, y, 160, 64, "pcb2", 8))
        parts.append(text(570, y + 28, title, "white b", "middle"))
        parts.append(text(570, y + 48, detail, "dim s", "middle"))
    parts.append(path("M338 92C410 92 410 130 482 130", "thin s-accent", both))
    parts.append(path("M338 170C410 170 410 154 482 154", "thin s-accent", both))
    parts.append(path("M490 248C410 248 410 268 338 268", "thin s-rx", 'marker-end="url(#a-rx)"'))
    parts.append(text(410, 80, "either one", "muted xs", "middle"))
    parts.append(text(410, 290, "receive only", "muted xs", "middle"))
    parts.append(rect(800, 126, 120, 108, "tgt", 10))
    parts.append(text(860, 174, "Target", "white b", "middle"))
    parts.append(text(860, 194, "3.3 V UART", "dim s", "middle"))
    parts.append(path("M670 156H792", "thin s-tx", 'marker-end="url(#a-tx)"'))
    parts.append(path("M800 204H678", "thin s-rx", 'marker-end="url(#a-rx)"'))
    parts.append(text(735, 146, "TX", "b s", "middle") + text(735, 226, "RX", "b s", "middle"))
    parts.append(
        text(
            480,
            332,
            "UART1 uses ports 4001 and 4101. UART2, on the ESP32-S3, uses 4002 and 4102.",
            "muted s",
            "middle",
        )
    )
    return 960, 350, parts


def wifi_led():
    # On and off times in milliseconds, as radio_timings in app/src/indicator.c.
    rows = (
        ("Joining", "wifi=joining or wifi=dhcp", (400, 600)),
        ("Retrying", "wifi=retry", (100, 150, 100, 1650)),
        ("Online, idle", "wifi=online, no session", (75, 4925)),
        ("Online, in use", "a writer or monitor is connected", (75, 925)),
    )
    x0, scale, span = 330, 0.115, 5000
    parts = [text(480, 34, "Five seconds of each pattern, after wifi led-on", "muted", "middle")]
    for i, (title, detail, timings) in enumerate(rows):
        base, top = 96 + i * 58, 72 + i * 58
        parts.append(text(40, base - 12, title, "b") + text(40, base + 6, detail, "muted s"))
        t, edges = 0, [f"M{x0} {base}"]
        while t < span:
            for phase, ms in enumerate(timings):
                w = min(ms, span - t) * scale
                if phase % 2 == 0 and w > 0:
                    x = x0 + t * scale
                    parts.append(rect(x, top, w, base - top, "f-led", 2, 'opacity=".28"'))
                    edges.append(f"V{top}h{w:.1f}V{base}")
                else:
                    edges.append(f"h{w:.1f}")
                t += ms
                if t >= span:
                    break
        parts.append(path("".join(edges), "thin s-led", 'style="stroke-width:2.5"'))
    axis = 96 + 3 * 58 + 22
    for second in range(6):
        x = x0 + second * 1000 * scale
        parts.append(path(f"M{x} {axis}v6", "thin s-muted"))
        parts.append(text(x, axis + 24, f"{second} s", "muted xs", "middle"))
    return 960, 330, parts


def links(parts, x0, bx, by, s, usb_y, wifi_y):
    """USB and Wi-Fi links from x0 to a board at bx, by, with its two UART labels."""
    mid = (x0 + bx) / 2
    parts.append(wire(f"M{x0} {usb_y}H{bx - 4}", "usb"))
    parts.append(
        path(
            f"M{x0 + 6} {wifi_y}H{bx - 10}",
            "thin s-accent dash",
            'marker-start="url(#a-accent)" marker-end="url(#a-accent)"',
        )
    )
    parts.append(text(mid, usb_y - 12, "USB", "b s", "middle"))
    parts.append(text(mid, wifi_y - 12, "Wi-Fi", "b s", "middle"))
    parts.append(text(mid, wifi_y + 20, "encrypted", "muted xs", "middle"))
    parts.append(board(bx, by, s))
    for n in (0, 1):
        px, py = pin(1 + 10 * n, bx, by, s)
        parts.append(pill(px - 14, py + PITCH * s, f"UART{n}", "ink", "end")[0])


def local_port(kind):
    tunnel = kind == "tunnel"
    parts = [rect(30, 70, 250, 150, "panel", 12)]
    parts.append(text(50, 102, "Your test or tool" if tunnel else "Your serial app", "b"))
    names = (
        ("labgrid", "pySerial", "Miniterm", "gensio")
        if tunnel
        else ("picocom", "tio", "Minicom", "pySerial")
    )
    for i, name in enumerate(names):
        x, y = 50 + (i % 2) * 112, 122 + (i // 2) * 44
        parts.append(rect(x, y, 100, 32, "bg", 8, 'stroke="var(--line)"'))
        parts.append(text(x + 50, y + 21, name, "s", "middle"))
    both = 'marker-start="url(#a-accent)" marker-end="url(#a-accent)"'
    parts.append(path("M290 145H400", "thin s-accent", both))
    parts.append(text(345, 132, "RFC 2217" if tunnel else "virtual port", "b s", "middle"))
    parts.append(text(345, 166, "local only", "muted xs", "middle"))
    parts.append(rect(410, 70, 200, 150, "bg", 12, 'stroke="var(--line)"'))
    parts.append(pill(510, 104, f"tznprobe {kind}", "accent", "middle")[0])
    notes = (
        ("keeps running", "one client at a time", "opens the UART per client")
        if tunnel
        else ("runs in the background", "holds the UART", "until tznprobe detach")
    )
    for i, note in enumerate(notes):
        parts.append(text(510, 142 + i * 22, note, "muted s", "middle"))
    address = "rfc2217://127.0.0.1:7000" if tunnel else "~/.tznprobe/ports/bench/uart0"
    parts.append(text(320, 262, address, "mono s", "middle"))
    parts.append(
        text(
            320,
            282,
            "the address your client opens" if tunnel else "the port your app opens",
            "muted xs",
            "middle",
        )
    )
    links(parts, 618, 760, 40, 0.72, 118, 215)
    return 960, 300, parts


def window(height):
    """Frame, sidebar and product mark shared by the drawings of the desktop app."""
    line = 'stroke="var(--line)"'
    parts = [rect(20, 20, 920, height, "bg", 12, line), rect(20, 20, 270, height, "panel", 12)]
    parts.append(rect(40, 40, 28, 28, "f-accent", 7))
    parts.append(path("M46 50h5l8 8h5M46 58h5l8-8h5", "thin", 'stroke="#fff"'))
    parts.append(text(78, 62, "tznprobe", "b l"))
    return parts


NAV = (
    "Serial",
    "Recordings",
    "Target control",
    "Workflows",
    "Coding agents",
    "Ask",
    "Serial apps",
    "Wi-Fi",
    "Firmware",
)


def nav(current):
    """Side navigation of the desktop app. The line under it is at y = 315."""
    parts = []
    for i, name in enumerate(NAV):
        y = 80 + i * 25
        if name == current:
            parts.append(rect(40, y, 230, 24, "f-accent", 6))
        parts.append(text(52, y + 17, name, "onpill b s" if name == current else "s"))
    parts.append(path("M40 315H270", "thin s-line"))
    return parts


def button(x, y, label, primary=False, h=26):
    w = len(label) * 6.6 + 24
    cls = "f-accent" if primary else "bg"
    extra = "" if primary else 'stroke="var(--line)"'
    return w, rect(x, y, w, h, cls, 6, extra) + text(
        x + w / 2, y + h / 2 + 4.5, label, "onpill b s" if primary else "s", "middle"
    )


def firmware():
    parts = window(490)
    parts += nav("Firmware")
    side = len(parts)
    parts.append(text(40, 264, "Probes", "muted xs b"))
    parts.append(
        rect(40, 274, 230, 28, "bg", 6, 'stroke="var(--accent)"')
        + text(52, 293, "bench   USB", "b s")
    )
    for i, row in enumerate(
        ("Disconnect target wiring before", "updating. Firmware operations", "use USB.")
    ):
        parts.append(text(40, 334 + i * 17, row, "muted s"))
    # The navigation is nine items long, so the rest of the sidebar sits lower.
    parts[side:] = ['<g transform="translate(0 75)">' + "".join(parts[side:]) + "</g>"]
    parts.append(text(306, 62, "Probe firmware", "b l"))
    parts.append(text(306, 84, "Pico W  ·  ESP32-S3 N16R8  ·  USB only", "muted s"))
    notice = (
        "Private bench evaluation only. Both firmware 3.0.0 images supplied with tznprobe 4.0",
        "use non-unique USB IDs. Use only on your own test boards. Do not manufacture, sell or",
        "redistribute devices with this firmware installed.",
    )
    for i, row in enumerate(notice):
        parts.append(text(306, 106 + i * 16, row, "s b"))
    y = 172
    parts.append(text(306, y, "Installed on the selected probe", "muted xs b"))
    w, item = button(306, y + 10, "Read over USB")
    parts.append(item + text(306 + w + 12, y + 28, "2.3.0 · normal · 5f74987e15d1", "mono s"))
    y = 236
    parts.append(text(306, y, "Latest compatible release", "muted xs b"))
    w, item = button(306, y + 10, "Check for updates")
    parts.append(item)
    x = 306 + w + 12
    parts.append(text(x, y + 28, "3.0.0", "b s") + text(x + 40, y + 28, "update available", "s"))
    parts.append(text(x + 142, y + 28, "Release notes", "accent s"))
    parts.append(button(x + 230, y + 10, "Download…")[1])
    parts.append(path("M306 288H924", "thin s-line"))
    y = 312
    parts.append(text(306, y, "Install firmware", "muted xs b"))
    w, item = button(306, y + 10, "Latest stable", True)
    parts.append(item + button(306 + w + 6, y + 10, "Choose firmware…")[1])
    parts.append(text(306, y + 58, "Selected USB probe · 0123456789abcdef", "s"))
    w, item = button(306, y + 70, "Review flash", True, 32)
    parts.append(item + button(306 + w + 8, y + 73, "Enter recovery…")[1])
    parts.append(path("M306 430H924", "thin s-line"))
    parts.append(text(306, 454, "Manual recovery", "muted xs b"))
    parts.append(button(306, 464, "Refresh recovery devices")[1])
    for n, (x, y) in enumerate(
        ((282, 363), (662, 195), (790, 259), (566, 398), (510, 477)), start=1
    ):
        parts.append(badge(x, y, str(n)))
    return 960, 530, parts


def app():
    line = 'stroke="var(--line)"'
    parts = window(680)
    parts += nav("Serial")
    side = len(parts)
    parts.append(text(40, 264, "Probes", "muted xs b"))
    parts.append(
        rect(40, 274, 230, 28, "bg", 6, 'stroke="var(--accent)"')
        + text(52, 293, "bench   USB  Wi-Fi saved", "b s")
    )
    parts.append(text(52, 320, "probe-example.local", "muted xs"))
    parts.append(
        rect(40, 328, 230, 26, "bg", 6, line) + text(52, 346, "UART0    usb terminal", "s")
    )
    parts.append(text(52, 372, "UART1    –", "s"))
    parts.append(path("M40 386H270", "thin s-line"))
    parts.append(text(40, 408, "Connection", "muted xs b"))
    for i, name in enumerate(("Auto", "USB", "Wi-Fi")):
        x = 40 + i * 62
        parts.append(
            rect(x, 418, 56, 26, "f-accent" if i == 0 else "bg", 6, "" if i == 0 else line)
        )
        parts.append(text(x + 28, 436, name, "onpill b s" if i == 0 else "s", "middle"))
    parts.append(rect(40, 456, 14, 14, "bg", 3, line) + text(62, 468, "Private session", "s"))
    parts.append(
        rect(160, 452, 100, 22, "f-ok", 11)
        + text(210, 467, "Recording on", "onpill b xs", "middle")
    )
    for x, w, value in ((40, 84, "115200"), (130, 50, "8N1"), (186, 60, "CR ▾")):
        parts.append(rect(x, 486, w, 26, "bg", 6, line) + text(x + 10, 504, value, "mono s"))
    parts.append(rect(40, 524, 14, 14, "bg", 3, line) + text(62, 536, "Read-only monitor", "s"))
    parts.append(
        rect(40, 550, 230, 32, "f-accent", 8)
        + text(155, 571, "Open terminal", "onpill b", "middle")
    )
    parts.append(
        rect(40, 590, 176, 26, "bg", 6, line) + text(52, 608, "USB management console", "s")
    )
    parts.append(button(40, 624, "Diagnose")[1])
    parts[side:] = ['<g transform="translate(0 75)">' + "".join(parts[side:]) + "</g>"]
    # The sidebar is taller than the terminal area, as in the app.
    parts[0] = rect(20, 20, 920, 730, "bg", 12, line)
    parts[1] = rect(20, 20, 270, 730, "panel", 12)
    # Tabs, toolbar and the terminal
    parts.append(
        rect(306, 36, 178, 28, "panel", 6) + text(318, 55, "bench · UART0 · USB   ×", "b s")
    )
    parts.append(text(500, 55, "bench · UART1 · Wi-Fi · monitor   ×", "muted s"))
    parts.append(rect(760, 44, 14, 14, "bg", 3, line) + text(782, 56, "Split", "s"))
    parts.append(path("M306 74H924", "thin s-line"))
    parts.append(text(306, 98, "bench · UART0 · USB", "b s"))
    parts.append(rect(446, 82, 92, 24, "bg", 6, line) + text(492, 99, "Disconnect", "s", "middle"))
    parts.append(text(550, 99, "Connected", "muted s"))
    parts.append(text(306, 130, "RX 2048   TX 16", "mono s"))
    x = 420
    for name in ("Hex", "Timestamps"):
        parts.append(rect(x, 119, 14, 14, "bg", 3, line) + text(x + 20, 131, name, "s"))
        x += 30 + len(name) * 6.5
    for name in ("Copy screen", "Save log", "Clear"):
        w = len(name) * 6.5 + 18
        parts.append(rect(x, 114, w, 24, "bg", 6, line) + text(x + w / 2, 131, name, "s", "middle"))
        x += w + 6
    parts.append(
        rect(x, 114, 924 - x, 24, "bg", 6, line) + text(x + 10, 131, "Find in log", "muted s")
    )
    parts.append(rect(306, 150, 618, 530, "term", 8))
    rows = (
        "U-Boot 2024.07",
        "",
        "Hit any key to stop autoboot:  0",
        "Starting kernel ...",
        "",
        "[    0.000000] Linux version 6.6.0",
        "[    1.204311] Run /sbin/init as init process",
        "",
        "board login: _",
    )
    for i, row in enumerate(rows):
        parts.append(text(322, 178 + i * 22, row, "termink mono s"))
    parts.append(text(306, 704, "Ready", "muted s"))
    spots = ((282, 92), (282, 416), (282, 575), (860, 51), (700, 94))
    for n, (x, y) in enumerate(spots, start=1):
        parts.append(badge(x, y, str(n)))
    return 960, 770, parts


def app_control():
    line = 'stroke="var(--line)"'
    parts = window(450)
    parts += nav("Target control")
    for i, row in enumerate(("The target description picks", "the probe and the UART.")):
        parts.append(text(40, 340 + i * 17, row, "muted s"))
    parts.append(text(306, 62, "Target control", "b l"))
    parts.append(rect(306, 80, 618, 46, "panel", 8, line))
    parts.append(rect(318, 90, 120, 26, "bg", 6, line) + text(330, 108, "linux-board  ▾", "s"))
    x = 450
    for i, name in enumerate(("Auto", "USB", "Wi-Fi")):
        parts.append(
            rect(x, 90, 52, 26, "f-accent" if i == 1 else "bg", 6, "" if i == 1 else line)
            + text(x + 26, 108, name, "onpill b s" if i == 1 else "s", "middle")
        )
        x += 58
    w, item = button(x + 8, 90, "Import target…")
    parts.append(item + button(x + 16 + w, 90, "Read state")[1])
    parts.append(text(306, 148, "Outputs", "muted xs b"))
    parts.append(rect(306, 156, 618, 262, "panel", 8, line))
    parts.append(text(320, 180, "bench  ·  UART 0  ·  USB", "b s"))
    parts.append(
        text(
            320, 198, "Probe 0123456789abcdef  ·  Fixture revision 12  ·  Read 4 s ago", "muted xs"
        )
    )
    parts.append(
        rect(320, 208, 590, 28, "bg", 6, 'stroke="var(--accent)"')
        + text(332, 227, "These are the levels the probe set. It measures nothing.", "s")
    )
    rows = (
        ("Supply · GP4", "On", "accent", ("Switch on", "Switch off", "Cycle")),
        ("Reset · GP2", "Released", "muted", ("Pulse", "Hold", "Release")),
        ("Power button · GP3", "Released", "muted", ("Press",)),
        ("Recovery strap · GP5", "Released", "muted", ("Run recipe", "Hold", "Release")),
    )
    for i, (name, state, color, actions) in enumerate(rows):
        y = 250 + i * 34
        parts.append(text(320, y + 18, name, "b s"))
        parts.append(pill(470, y + 13, state, color)[0])
        x = 566
        for label in actions:
            w, item = button(x, y, label)
            parts.append(item)
            x += w + 6
    parts.append(text(320, 404, "Last action", "s") + pill(396, 400, "Completed", "ok")[0])
    for n, (x, y) in enumerate(((306, 103), (894, 103), (540, 263), (906, 263)), start=1):
        parts.append(badge(x - 14 if n in (1, 3) else x + 22, y, str(n)))
    return 960, 490, parts


def box(x, y, w, h, title, lines=(), cls="bg", title_cls="b"):
    """Outlined box with a title and muted lines, all centered."""
    extra = 'stroke="var(--line)"' if cls == "bg" else ""
    parts = [rect(x, y, w, h, cls, 12, extra)]
    top = y + h / 2 - 8 * len(lines) + 5
    parts.append(text(x + w / 2, top, title, title_cls, "middle"))
    for i, row in enumerate(lines):
        parts.append(text(x + w / 2, top + 19 + i * 16, row, "muted s", "middle"))
    return "".join(parts)


def arrow(d, color="accent", dash=False, both=False):
    marks = f'marker-end="url(#a-{color})"'
    if both:
        marks += f' marker-start="url(#a-{color})"'
    return path(d, f"thin s-{color}" + (" dash" if dash else ""), marks)


def ways():
    parts = []
    rows = (
        ("Terminal", "command line or desktop app", "terminal", False),
        ("Coding agents", "Claude Code · Codex · others", "agent mcp", True),
        ("Ask a model", "local, or your provider", "ask", True),
        (
            "Scripts and lab automation",
            "workflows · labgrid · pySerial",
            "workflow · tunnel",
            False,
        ),
        ("Existing serial apps", "picocom · tio · Minicom", "attach", False),
    )
    parts.append(rect(350, 24, 200, 404, "panel", 12))
    parts.append(text(450, 52, "tznprobe", "b l", "middle"))
    parts.append(text(450, 70, "on your computer", "muted s", "middle"))
    for i, (title, detail, command, asks) in enumerate(rows):
        y = 86 + i * 68
        parts.append(rect(30, y, 250, 56, "bg", 12, 'stroke="var(--line)"'))
        parts.append(text(46, y + 24, title, "b"))
        parts.append(text(46, y + 43, detail, "muted s"))
        parts.append(arrow(f"M288 {y + 28}H364", dash=asks))
        if asks:
            parts.append(text(320, y + 19, "asks you", "muted xs", "middle"))
        parts.append(pill(450, y + 28, command, "accent", "middle")[0])
    links(parts, 558, 726, 96, 0.8, 186, 298)
    parts.append(text(842, 186, "Probe", "b"))
    parts.append(text(842, 206, "two or three", "muted s"))
    parts.append(text(842, 222, "3.3 V UARTs", "muted s"))
    parts.append(
        text(480, 452, "What the target prints is recorded on your computer.", "muted", "middle")
    )
    parts.append(
        text(480, 472, "An agent or a model reads it only after you approve.", "muted", "middle")
    )
    return 960, 490, parts


def recording():
    parts = [box(30, 96, 130, 84, "Target", ("prints bytes",))]
    parts.append(arrow("M168 138H212"))
    parts.append(rect(220, 30, 300, 270, "panel", 12))
    parts.append(text(370, 58, "A session in tznprobe", "b", "middle"))
    rows = (
        (True, "Terminal, tunnel, virtual port,", "scripted session, workflow"),
        (False, "Private session", ""),
        (False, "Read-only monitor", ""),
        (False, "Management console", ""),
    )
    y = 100
    for good, first, second in rows:
        parts.append(mark(250, y, good))
        parts.append(text(276, y + (-3 if second else 5), first, "s b" if good else "s"))
        if second:
            parts.append(text(276, y + 14, second, "s b"))
        y += 62 if second else 48
    parts.append(arrow("M528 104H572"))
    parts.append(text(550, 92, "saved", "muted xs", "middle"))
    lines = ("on your computer", "7 days or 1 GiB", "", "you can read, pause,", "pin and delete")
    parts.append(box(580, 44, 160, 172, "Local history", lines))
    for y, title in ((44, "Coding agent"), (140, "A model")):
        parts.append(arrow(f"M748 {y + 38}H792", "muted", dash=True))
        parts.append(box(800, y, 136, 76, title))
    parts.append(pill(868, 250, "only when you approve", "accent", "middle")[0])
    return 960, 330, parts


def capture():
    parts = [box(30, 108, 130, 84, "Target", ("prints bytes",))]
    parts.append(arrow("M168 150H212"))
    parts.append(rect(220, 24, 330, 252, "panel", 12))
    parts.append(text(385, 52, "ESP32-S3 probe", "b", "middle"))
    parts.append(box(240, 70, 290, 84, "An open session", ("terminal, tunnel, workflow",)))
    lines = ("newest 1 MiB of each UART", "in memory, until power is lost")
    parts.append(box(240, 172, 290, 88, "Probe capture, once armed", lines))
    parts.append(arrow("M558 112H642"))
    parts.append(text(600, 100, "saved", "muted xs", "middle"))
    lines = ("7 days or 1 GiB", "nothing when private")
    parts.append(box(650, 70, 280, 84, "History on your computer", lines))
    parts.append(arrow("M558 216H642", "muted", dash=True))
    parts.append(text(600, 204, "export, USB", "muted xs", "middle"))
    parts.append(box(650, 172, 280, 88, "A file you name", ("the bytes only,", "no arrival times")))
    return 960, 300, parts


def approval():
    parts = [box(30, 112, 150, 96, "Coding agent", ("Claude Code,", "Codex, others"))]
    parts.append(arrow("M188 160H232", both=True))
    parts.append(text(210, 148, "MCP", "b xs", "middle"))
    parts.append(rect(240, 30, 290, 270, "panel", 12))
    parts.append(text(385, 58, "tznprobe agent mcp", "b mono", "middle"))
    parts.append(text(262, 90, "Answered at once", "muted xs b"))
    for i, name in enumerate(("list_recordings", "list_targets")):
        parts.append(text(262, 112 + i * 20, name, "mono s"))
    parts.append(path("M262 146H508", "thin s-line"))
    parts.append(text(262, 170, "Waits for your answer", "muted xs b"))
    waits = ("read_recording", "analyze_recording", "uart_exchange", "run_workflow")
    for i, name in enumerate(waits):
        parts.append(text(262, 192 + i * 20, name, "mono s"))
    parts.append(arrow("M538 220H592"))
    parts.append(rect(600, 30, 330, 270, "bg", 12, 'stroke="var(--line)"'))
    parts.append(text(765, 58, "You decide", "b", "middle"))
    parts.append(text(765, 78, "within 30 seconds, or it is refused", "muted s", "middle"))
    rows = (
        ("Allow once", "this one call", True),
        ("Allow for 1 hour", "the same request again", False),
        ("Deny", "the call fails", False),
    )
    for i, (label, detail, primary) in enumerate(rows):
        y = 100 + i * 46
        w, item = button(624, y, label, primary, 30)
        parts.append(item + text(624 + w + 12, y + 20, detail, "muted s"))
    parts.append(text(765, 258, "in Coding agents, or with", "muted s", "middle"))
    parts.append(text(765, 276, "tznprobe agent decide", "mono s", "middle"))
    return 960, 330, parts


def workflow():
    parts = []
    steps = (
        ("Preview", ("you review", "every step"), False),
        ("reset", ("optional pulse,", "one per run"), True),
        ("send", ("exact text",), False),
        ("expect · ready", ("a marker within", "N seconds"), False),
        ("Report", ("steps, bytes,", "recording, error"), False),
    )
    for i, (title, lines, optional) in enumerate(steps):
        x = 36 + i * 182
        cls = "b mono" if 0 < i < 4 else "b"
        parts.append(box(x, 110, 152, 84, title, lines, "bg", cls))
        if optional:
            parts.append(
                rect(
                    x,
                    110,
                    152,
                    84,
                    "bg",
                    12,
                    'stroke="var(--muted)" stroke-dasharray="5 6" fill-opacity="0"',
                )
            )
        if i < 4:
            parts.append(arrow(f"M{x + 158} 152H{x + 176}"))
    parts.append(path("M218 96V80H734V96", "thin s-muted"))
    parts.append(text(476, 68, "UART open and recorded for the run", "muted s", "middle"))
    parts.append(path("M218 208V224H734V208", "thin s-bad"))
    parts.append(
        text(476, 246, "A fault marker, a timeout or Ctrl+C stops the run here", "s", "middle")
    )
    parts.append(text(476, 266, "Nothing is retried", "muted s", "middle"))
    parts.append(text(36, 44, "tznprobe workflow run check.toml", "mono s"))
    return 960, 300, parts


def fixture_pins():
    s, bx, by = 0.94, 560, 22
    lines = {4: "jump", 5: "jump", 14: "jump", 15: "jump"}
    parts = [board(bx, by, s, {**UART, **lines})]
    rows = (
        (4, "GP2 · reset"),
        (5, "GP3 · power button"),
        (14, "GP10 · reset"),
        (15, "GP11 · power button"),
    )
    for n, label in rows:
        px, py = pin(n, bx, by, s)
        off = -13 if n % 10 == 4 else 13
        parts.append(path(f"M{px - 9} {py}L{px - 26} {py + off}", "thin s-jump"))
        svg, far = pill(px - 26, py + off, label, "jump", "end")
        parts.append(svg)
        parts.append(text(far - 10, py + off + 4, f"pin {n}", "muted xs", "end"))
    for uart, first in (("UART0", 4), ("UART1", 14)):
        top, bottom = pin(first, bx, by, s)[1], pin(first + 1, bx, by, s)[1]
        mid = (top + bottom) / 2
        parts.append(path(f"M320 {top - 24}h-8V{bottom + 24}h8", "thin s-muted"))
        parts.append(text(304, mid + 5, uart, "b s", "end"))
        parts.append(arrow(f"M258 {mid}H236", "muted"))
    parts.append(
        box(
            96,
            40,
            132,
            230,
            "Isolated fixture",
            ("limits current", "own pull-ups", "own time limit", "safe at power-up"),
            "panel",
        )
    )
    parts.append(arrow("M88 155H66", "muted"))
    parts.append(text(34, 150, "Target", "b s", "middle"))
    parts.append(text(34, 166, "inputs", "muted xs", "middle"))
    x = 720
    parts.append(text(x, 60, "One pulse", "b"))
    parts.append(path(f"M{x} 96h40v44h60v-44h90", "thin s-jump"))
    parts.append(text(x + 70, 162, "low", "muted xs", "middle"))
    parts.append(text(x, 196, "reset: about 100 ms", "s"))
    parts.append(text(x, 216, "power button: about 250 ms", "s"))
    parts.append(text(x, 244, "Then an input again.", "muted s"))
    parts.append(text(x, 262, "No new pulse for 2 s.", "muted s"))
    parts.append(text(x, 280, "Never driven high.", "muted s"))
    return 960, 320, parts


def carrier():
    parts = [
        rect(28, 32, 904, 306, "panel", 24),
        board(425, 49, 0.87),
        text(480, 327, "Pico W", "b", "middle"),
        text(480, 21, "USB · BOOTSEL", "b", "middle"),
    ]
    for i, x in enumerate((65, 639)):
        parts.append(box(x, 62, 256, 72, f"Target {i + 1}", [f"UART{i} · TX / RX"]))
        parts.append(box(x, 151, 256, 80, "Protected control", ["Reset · button · recovery"]))
        parts.append(box(x, 248, 256, 60, "External supply switch"))
        for y in (98, 191, 278):
            parts.append(arrow(f"M{321 if i == 0 else 545} {y} h94", both=True))
    return 960, 370, parts


def control_outputs():
    parts = [rect(36, 48, 204, 264, "panel", 12)]
    parts.append(text(138, 76, "Probe", "b", "middle"))
    parts.append(text(138, 94, "UART0 on a Pico W", "muted s", "middle"))
    parts.append(rect(396, 48, 176, 264, "bg", 12, 'stroke="var(--muted)" stroke-dasharray="5 6"'))
    parts.append(text(484, 76, "Protected fixture", "b", "middle"))
    parts.append(text(484, 94, "you build this", "muted s", "middle"))
    parts.append(rect(708, 48, 216, 264, "tgt", 12))
    parts.append(text(816, 76, "Target", "white b", "middle"))
    rows = (
        ("GP2", "reset", "100 ms pulse", "Reset input", "accent"),
        ("GP3", "power button", "250 ms press", "Power button", "accent"),
        ("GP4", "supply", "stays on or off", "External power switch", "tx"),
        ("GP5", "recovery", "held, then released", "Boot-mode strap", "jump"),
    )
    for i, (gp, name, how, to, color) in enumerate(rows):
        y = 134 + i * 50
        svg, far = pill(56, y, gp, color if color != "accent" else "muted")
        parts.append(svg)
        parts.append(text(far + 8, y + 4, name, "s"))
        stroke = "muted" if color == "jump" else color
        parts.append(arrow(f"M246 {y}H388", stroke))
        parts.append(text(484, y + 4, how, "s", "middle"))
        parts.append(arrow(f"M578 {y}H700", stroke))
        parts.append(text(816, y + 4, to, "white s", "middle"))
    parts.append(
        text(
            480,
            340,
            "The probe reports the levels it set. Nothing is measured: no voltage, no boot result.",
            "muted s",
            "middle",
        )
    )
    return 960, 360, parts


def recovery_recipe():
    parts = [
        text(48, 44, 'method = "cold_boot"', "b mono"),
        text(520, 44, 'method = "reset"', "b mono"),
        path("M480 28V306", "thin s-line"),
    ]

    def span(x1, x2, y, label):
        ends = f"M{x1} {y - 5}V{y + 5}M{x2} {y - 5}V{y + 5}"
        parts.append(path(f"{ends}M{x1} {y}H{x2}", "thin s-muted"))
        parts.append(text((x1 + x2) / 2, y + 20, label, "mono xs", "middle"))

    # Cold boot: supply off, strap asserted, supply on, strap released.
    parts.append(text(48, 96, "Supply", "b s"))
    parts.append(path("M110 84H150V114H290V84H440", "thin s-tx"))
    parts.append(text(132, 76, "on", "muted xs", "middle"))
    parts.append(text(220, 132, "off", "muted xs", "middle"))
    parts.append(text(366, 76, "on, and stays on", "muted xs", "middle"))
    parts.append(text(48, 186, "Strap", "b s"))
    parts.append(path("M110 198H240V168H400V198H440", "thin s-jump"))
    parts.append(text(320, 160, "asserted", "muted xs", "middle"))
    span(150, 240, 240, "discharge_ms")
    span(240, 290, 270, "setup_ms")
    span(290, 400, 240, "sample_ms")
    # Reset: strap asserted, reset pulsed, strap released.
    parts.append(text(520, 96, "Strap", "b s"))
    parts.append(path("M580 114H610V84H870V114H910", "thin s-jump"))
    parts.append(text(740, 76, "asserted", "muted xs", "middle"))
    parts.append(text(520, 186, "Reset", "b s"))
    parts.append(path("M580 168H690V198H720V168H910", "thin s-accent"))
    parts.append(text(705, 216, "100 ms", "muted xs", "middle"))
    span(610, 690, 250, "setup_ms")
    span(720, 870, 250, "sample_ms")
    parts.append(
        text(
            480,
            318,
            "Started once, then timed by the probe's firmware. The host only reads the outcome.",
            "muted s",
            "middle",
        )
    )
    return 960, 330, parts


def control_flow():
    parts = [text(36, 44, "tznprobe recovery enter linux-board", "mono s")]
    steps = (
        ("Preview", ("target, pins,", "levels and times")),
        ("Confirm", ("you approve that", "exact preview")),
        ("Probe checks", ("nothing changed", "since the preview")),
        ("Firmware runs", ("the timing,", "by itself")),
        ("Outcome", ("read back", "by the app")),
    )
    for i, (title, lines) in enumerate(steps):
        x = 36 + i * 182
        parts.append(box(x, 70, 152, 84, title, lines))
        if i < 4:
            parts.append(arrow(f"M{x + 158} 112H{x + 176}"))
    parts.append(path("M840 160V184", "thin s-muted"))
    rows = (
        (True, "completed · cancelled", "the levels the probe applied are in the report"),
        (False, "rejected · exit code 3", "nothing was changed: fix the cause, then run it again"),
        (False, "unknown · exit code 4", "it may have run: read the status, never repeat it"),
    )
    for i, (good, title, note) in enumerate(rows):
        y = 204 + i * 32
        parts.append(mark(300, y, good))
        parts.append(text(326, y + 5, title, "b s"))
        parts.append(text(500, y + 5, note, "muted s"))
    return 960, 300, parts


def workers():
    parts = []
    rows = (
        ("labgrid, power only", "tznprobe power on|off|cycle --yes", "runs commands", "accent"),
        ("labgrid, digital signals", "serve --isolated-worker-port", "no password", "bad"),
        ("Your script or tool", "serve --token-file", "bearer token", "accent"),
        ("LAVA dispatcher", "tznprobe power … · recovery …", "runs commands", "accent"),
    )
    for i, (who, how, note, color) in enumerate(rows):
        y = 34 + i * 64
        parts.append(box(36, y, 214, 48, who))
        parts.append(arrow(f"M256 {y + 24}H292", color))
        parts.append(rect(298, y, 340, 48, "panel", 12))
        parts.append(text(314, y + 22, how, "mono s"))
        parts.append(text(314, y + 39, note, "muted xs" if color != "bad" else "xs b"))
        parts.append(arrow(f"M644 {y + 24}H690", color))
    chain = ("probe", "your fixture", "target")
    parts.append(box(696, 34, 228, 240, "tznprobe on the worker", chain, "panel"))
    parts.append(
        text(
            480,
            308,
            "Serial has its own tunnel or virtual port. One of these controls a channel at a time.",
            "muted s",
            "middle",
        )
    )
    return 960, 330, parts


# ESP32-S3-DevKitC-1 style board, module at the top and USB at the bottom. Header
# names as printed on the board, from Espressif's user guide (J1 left, J3 right).
SW, SH, SP, S0 = 154, 374, 15.24, 28
S3_LEFT = "3V3 3V3 RST 4 5 6 7 15 16 17 18 8 3 46 9 10 11 12 13 14 5V G".split()
S3_RIGHT = "G TX RX 1 2 42 41 40 39 38 37 36 35 0 45 48 47 21 20 19 G G".split()
S3_UARTS = (("UART0", "17", "18"), ("UART1", "15", "16"), ("UART2", "13", "14"))


def s3_pin(name, x, y, s=1):
    """Pad center of a uniquely named J1 or J3 pin."""
    left = name in S3_LEFT
    row = (S3_LEFT if left else S3_RIGHT).index(name)
    return x + s * (7 if left else SW - 7), y + s * (S0 + SP * row)


def s3_board(x, y, s=1, buttons=False, usb=False):
    roles = {}
    for _, tx, rx in S3_UARTS:
        roles[tx], roles[rx] = "tx", "rx"
    parts = [f'<g transform="translate({x} {y}) scale({s})">', rect(0, 0, SW, SH, "chip", 8)]
    parts.append(rect(30, -10, 94, 130, "metal2", 3) + rect(37, 24, 80, 88, "metal", 3))
    parts.append(path("M42 14V-2h10v12h10V-2h10v12h10V-2h10v12h10V-2h10", "thin s-line"))
    parts.append(text(77, 66, "ESP32-S3", "b xs", "middle"))
    parts.append(text(77, 80, "N16R8", "xs", "middle"))
    for names, cx in ((S3_LEFT, 7), (S3_RIGHT, SW - 7)):
        for i, name in enumerate(names):
            color = "gnd" if name == "G" else roles.get(name) if cx == 7 else None
            cy = S0 + SP * i
            parts.append(rect(cx - 7, cy - 5, 14, 10, f"f-{color}" if color else "pad", 2))
            parts.append(f'<circle cx="{cx}" cy="{cy}" r="2.4" class="hole"/>')
    for cx, label in ((49, "BOOT"), (105, "RST")):
        parts.append(rect(cx - 13, 262, 26, 22, "btn", 3))
        parts.append(f'<circle cx="{cx}" cy="273" r="6" class="metal2"/>')
        parts.append(text(cx, 249, label, "white xs b", "middle"))
        if buttons:
            parts.append(
                f'<circle cx="{cx}" cy="273" r="17" class="thin s-accent" style="stroke-width:3"/>'
            )
    for cx, label in ((49, "USB"), (105, "COM")):
        parts.append(rect(cx - 19, 338, 38, 44, "metal", 4))
        parts.append(text(cx, 330, label, "white xs b", "middle"))
    if usb:
        parts.append(rect(24, 317, 50, 61, "thin s-accent", 6, 'style="stroke-width:3"'))
    parts.append("</g>")
    return "".join(parts)


def s3_pinout():
    s, bx, by = 1.5, 366, 62
    parts = [text(480, 28, "Top view, USB connectors down", "muted", "middle")]
    parts.append(s3_board(bx, by, s))
    for names, left in ((S3_LEFT, True), (S3_RIGHT, False)):
        for i, name in enumerate(names):
            py = by + s * (S0 + SP * i)
            edge = bx - 10 if left else bx + SW * s + 10
            strong = left and any(name in pins for _, *pins in S3_UARTS)
            cls = "mono b" if strong else "mono muted s"
            parts.append(text(edge, py + 4.5, name, cls, "end" if left else "start"))
    for label, tx, rx in S3_UARTS:
        top, bottom = s3_pin(tx, bx, by, s)[1], s3_pin(rx, bx, by, s)[1]
        parts.append(pill(bx - 42, top, "TX · to target RX", "tx", "end")[0])
        parts.append(pill(bx - 42, bottom, "RX · from target TX", "rx", "end")[0])
        parts.append(path(f"M150 {top - 9}h-8V{bottom + 9}h8", "thin s-muted"))
        parts.append(text(132, (top + bottom) / 2 + 6, label, "b l", "end"))
    for i in (0, 20, 21):
        py = by + s * (S0 + SP * i)
        parts.append(pill(bx + SW * s + 34, py, "GND", "gnd")[0])
    parts.append(pill(bx - 34, by + s * (S0 + SP * 21), "GND", "gnd", "end")[0])
    rows = ("Not a tznprobe UART:", "TX and RX here belong to", "the COM connector.")
    for i, row in enumerate(rows):
        parts.append(text(650, by + s * (S0 + SP) + 6 + i * 18, row, "s b" if not i else "muted s"))
    return 960, 660, parts


def s3_recovery():
    s = 1.35
    parts = []
    steps = (
        ("Use the connector marked USB", "Leave COM empty"),
        ("Hold BOOT, tap RST", "Then release BOOT"),
        ("The board is ready", "Refresh, or run firmware recovery"),
    )
    for i, (caption, detail) in enumerate(steps):
        cx = 165 + i * 315
        parts.append(rect(cx - 145, 20, 290, 330, "panel", 14))
        parts.append(badge(cx - 112, 54, str(i + 1)))
        parts.append(text(cx, 308, caption, "b", "middle"))
        parts.append(text(cx, 330, detail, "muted s", "middle"))
        if i == 2:
            parts.append(rect(cx - 122, 112, 244, 110, "term", 8))
            rows = ("$ tznprobe firmware recovery", "…", "3-5   /dev/ttyACM0")
            for n, row in enumerate(rows):
                parts.append(text(cx - 110, 146 + n * 26, row, "termink mono xs"))
            continue
        # Only the lower part of the board, from the buttons to the connectors.
        name = f"s3clip{i}"
        parts.append(
            f'<clipPath id="{name}"><rect x="{cx - 130}" y="84" width="260" height="200"/>'
            f'</clipPath><g clip-path="url(#{name})">'
        )
        parts.append(s3_board(cx - SW * s / 2, 84 - 236 * s, s, buttons=i == 1, usb=i == 0))
        parts.append("</g>")
    return 960, 370, parts


def s3_interfaces():
    parts = [rect(40, 116, 190, 110, "pcb", 12)]
    parts.append(text(135, 164, "tznprobe S3", "white b", "middle"))
    parts.append(text(135, 186, "one USB device", "dim s", "middle"))
    rows = (
        (40, "Probe console", "muted", "Open it in any serial terminal"),
        (212, "Probe channels", "accent", "Framed data. Only tznprobe opens it"),
    )
    for y, label, color, detail in rows:
        parts.append(path(f"M230 171C280 171 280 {y + 43} 324 {y + 43}", f"wire s-{color}"))
        parts.append(rect(324, y, 270, 86, "panel", 12))
        parts.append(text(342, y + 36, label, "mono b"))
        parts.append(text(342, y + 60, detail, "muted s"))
    parts.append(arrow("M602 255H644"))
    parts.append(pill(704, 255, "tznprobe", "accent", "middle")[0])
    for i in range(3):
        y = 176 + i * 58
        parts.append(path(f"M752 255C780 255 776 {y + 21} 800 {y + 21}", "thin s-accent"))
        parts.append(rect(800, y, 130, 42, "bg", 8, 'stroke="var(--line)"'))
        parts.append(text(865, y + 26, f"UART{i}", "mono b", "middle"))
    parts.append(text(704, 290, "terminal", "muted xs", "middle"))
    parts.append(text(704, 306, "tunnel · attach", "muted xs", "middle"))
    return 960, 360, parts


FIGURES = {
    "s3-pinout": s3_pinout,
    "s3-recovery": s3_recovery,
    "s3-interfaces": s3_interfaces,
    "app-control": app_control,
    "carrier": carrier,
    "overview": overview,
    "pinout": pinout,
    "crossover": crossover,
    "wiring-single": lambda: wiring(False),
    "wiring-dual": lambda: wiring(True),
    "voltage": voltage,
    "bootsel": bootsel,
    "interfaces": interfaces,
    "dataflow": dataflow,
    "session": session,
    "jumpers": jumpers,
    "modes": modes,
    "led": led,
    "wifi-overview": wifi_overview,
    "wifi-sessions": wifi_sessions,
    "wifi-led": wifi_led,
    "tunnel": lambda: local_port("tunnel"),
    "attach": lambda: local_port("attach"),
    "app": app,
    "firmware": firmware,
    "ways": ways,
    "recording": recording,
    "capture": capture,
    "approval": approval,
    "workflow": workflow,
    "fixture-pins": fixture_pins,
    "control-outputs": control_outputs,
    "recovery-recipe": recovery_recipe,
    "control-flow": control_flow,
    "workers": workers,
}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for name, draw in FIGURES.items():
        width, height, parts = draw()
        svg = (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" '
            f'width="{width}" height="{height}"><style>{STYLE}</style><defs>{DEFS}</defs>'
            f'<rect width="{width}" height="{height}" rx="14" class="bg"/>{"".join(parts)}</svg>\n'
        )
        (OUT / f"{name}.svg").write_text(svg)
        print(OUT / f"{name}.svg")


if __name__ == "__main__":
    main()
