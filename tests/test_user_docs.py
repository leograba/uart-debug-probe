"""Keep the static user guide navigable without a browser."""

import re
from html.parser import HTMLParser
from pathlib import Path

SITE = Path(__file__).resolve().parents[1] / "user-docs"
PAGES = sorted(SITE.glob("*.html"))
# Resolved here because the release build points SITE at a generated copy.
NOTICE = SITE.parent / "crates/tznprobe-firmware/FIRMWARE-EVALUATION.txt"


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids, self.links, self.files, self.nav, self.alts = [], [], [], [], []
        self.unlinkable = []  # section headings without an id
        self.in_nav = self.in_card = False
        self.feed(path.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.append(attrs["id"])
        if tag == "a":
            self.in_card = "card" in (attrs.get("class") or "").split()
        # A card is a link already, so its heading cannot hold another one.
        if tag in ("h2", "h3") and not self.in_card and "id" not in attrs:
            self.unlinkable.append(self.getpos()[0])
        if tag == "ol" and not self.nav:
            self.in_nav = True
        if tag == "a" and "href" in attrs:
            self.links.append(attrs["href"])
            if self.in_nav:
                self.nav.append(attrs["href"])
        if tag == "img":
            self.files.append(attrs["src"])
            self.alts.append(attrs.get("alt", ""))
        if tag in ("link", "script") and (attrs.get("href") or attrs.get("src")):
            self.files.append(attrs.get("href") or attrs.get("src"))

    def handle_endtag(self, tag):
        if tag == "ol":
            self.in_nav = False
        if tag == "a":
            self.in_card = False


def test_every_section_heading_has_a_permanent_unique_anchor():
    for path in PAGES:
        page = Page(path)
        assert not page.unlinkable, f"{path.name}: headings without an id at {page.unlinkable}"
        repeated = {name for name in page.ids if page.ids.count(name) > 1}
        assert not repeated, f"{path.name}: {repeated}"


def test_pages_share_navigation_and_resolve_local_references():
    pages = {path.name: Page(path) for path in PAGES}
    assert "index.html" in pages
    for name, page in pages.items():
        assert page.nav == pages["index.html"].nav, name
        assert sorted(page.nav) == sorted(pages), name
        assert all(len(alt) > 20 for alt in page.alts), name
        for file in page.files:
            assert (SITE / file).is_file(), f"{name}: {file}"
        for link in page.links:
            if re.match(r"https?://", link):
                continue
            target, _, anchor = link.partition("#")
            target = target or name
            if target == "llms.txt":  # the one published file that is not a page
                assert not anchor and (SITE / target).is_file(), f"{name}: {link}"
                continue
            assert target in pages, f"{name}: {link}"
            assert not anchor or anchor in pages[target].ids, f"{name}: {link}"


def test_illustrations_are_generated_and_self_contained():
    figures = sorted((SITE / "assets/img").glob("*.svg"))
    assert len(figures) > 10
    for figure in figures:
        text = figure.read_text()
        assert "<svg" in text and "href=" not in text.replace('href="#', ""), figure.name


def test_plain_index_for_agents_lists_every_page():
    index = (SITE / "llms.txt").read_text()
    links = re.findall(r"\]\(([^)]+)\)", index)
    assert sorted(links) == sorted(path.name for path in PAGES)


def test_evaluation_notice_comes_before_any_firmware_installation():
    notice = NOTICE.read_text().strip()
    page = (SITE / "get-started.html").read_text()
    article = page[page.index("<article") :]
    assert notice in article
    start = article.index(notice)
    assert start < article.index('href="https://pid.codes/1209/0001/"')
    for step in ('id="need"', 'id="bootsel"', 'id="flash"', "tznprobe firmware flash"):
        assert start < article.index(step), step
    assert notice in (SITE / "llms.txt").read_text()
