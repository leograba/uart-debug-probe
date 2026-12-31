// Optional enhancement only. Every page reads fine without JavaScript.

// Cover: aim the download button at the desktop app for this computer.
// Without a match it keeps pointing at the table of all downloads.
const download = document.getElementById("download");
if (download) {
  const fallback = { href: download.getAttribute("href"), label: download.textContent };
  const aim = (platform, system, build) => {
    const link = document.querySelector(
      `a[data-tool="tznprobe-gui"][data-platform="${platform}"]`
    );
    const note = document.getElementById("download-build");
    // No build for this computer: never leave an earlier, wrong guess in place.
    download.href = link ? link.href : fallback.href;
    download.textContent = link ? `Download for ${system}` : fallback.label;
    if (note) note.textContent = link ? `Desktop app for ${build} · ` : "";
  };
  const agent = navigator.userAgent;
  const system = navigator.userAgentData?.platform || navigator.platform || "";
  const tablet = /^mac/i.test(system) && navigator.maxTouchPoints > 1; // iPad posing as a Mac
  // Chromium hides the processor from the user agent and reports it only
  // here. Other browsers keep the first guess, and the note names it.
  const processor = (then) =>
    navigator.userAgentData
      ?.getHighEntropyValues(["architecture", "bitness"])
      .then((info) => then(info.architecture, info.bitness))
      .catch(() => {});
  if (/Android|iPhone|iPad|iPod/.test(agent) || tablet) {
    // Phones and tablets: there is no build to offer.
  } else if (/^win/i.test(system)) {
    aim("windows-x86_64", "Windows", "Windows x86-64");
  } else if (/^mac/i.test(system)) {
    // Safari and Firefox do not report the processor. Where Chromium reports
    // one without a build, "macos-x86" matches no download.
    aim("macos-arm64", "macOS", "macOS Apple silicon");
    processor((cpu) => cpu === "x86" && aim("macos-x86", "macOS", "macOS"));
  } else if (/Linux/.test(system) || /Linux/.test(agent)) {
    const arm = /aarch64|arm64/i.test(`${navigator.platform} ${agent}`);
    if (arm) aim("linux-arm64", "Linux", "Linux ARM64");
    else aim("linux-x86_64", "Linux", "Linux x86-64");
    // A 32-bit ARM system has no build: "linux-arm" matches no download.
    processor(
      (cpu, bits) =>
        cpu === "arm" && aim(bits === "32" ? "linux-arm" : "linux-arm64", "Linux", "Linux ARM64")
    );
  }
}

for (const block of document.querySelectorAll("pre[data-copy]")) {
  const button = document.createElement("button");
  button.className = "copy";
  button.type = "button";
  button.textContent = "Copy";
  button.addEventListener("click", async () => {
    // Copy the commands without prompts, comments or sample output.
    const clone = block.cloneNode(true);
    clone.querySelectorAll(".p, .o, .c, .copy").forEach((node) => node.remove());
    const text = clone.textContent
      .split("\n")
      .map((line) => line.trimEnd())
      .filter(Boolean)
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      button.textContent = "Copied";
    } catch {
      button.textContent = "Select and copy";
    }
    setTimeout(() => (button.textContent = "Copy"), 1600);
  });
  block.append(button);
}

// Section links. Every heading that is not inside a card has an id in the page.
const headings = [...document.querySelectorAll("main :is(h2, h3)[id]")];

// "On this page", beside the text in wide windows. Steps are left out: they
// are read in order, and their own links are enough. The cover has no list.
const listed = headings.filter((heading) => !heading.closest(".steps"));
const main = document.querySelector("main:not(.cover)");
if (main && listed.length) {
  const toc = document.createElement("aside");
  toc.className = "toc";
  toc.innerHTML = '<nav aria-labelledby="toc-title"><p id="toc-title">On this page</p><ul></ul></nav>';
  const links = listed.map((heading) => {
    const item = document.createElement("li");
    if (heading.tagName === "H3") item.className = "sub";
    const link = document.createElement("a");
    link.href = `#${heading.id}`;
    link.textContent = heading.textContent;
    item.append(link);
    toc.querySelector("ul").append(item);
    return link;
  });
  main.after(toc);

  // Mark the last section whose heading has passed the top of the window.
  const line = 80;
  let current;
  const mark = () => {
    const top = (heading) => heading.getBoundingClientRect().top;
    let index = listed.findLastIndex((heading) => top(heading) <= line);
    const root = document.documentElement;
    if (scrollY > 0 && scrollY + innerHeight >= root.scrollHeight - 2) {
      // The end of the page: the last sections cannot reach the top. Prefer
      // the one that was asked for.
      const asked = listed.findIndex((heading) => `#${heading.id}` === location.hash);
      index = asked > index ? asked : listed.length - 1;
    }
    if (links[index] === current) return;
    current?.removeAttribute("aria-current");
    current = links[index];
    if (!current) return;
    current.setAttribute("aria-current", "true");
    // Keep it in view in a long list, without moving the page.
    const box = toc.getBoundingClientRect();
    const row = current.getBoundingClientRect();
    if (row.top < box.top) toc.scrollTop -= box.top - row.top + line;
    else if (row.bottom > box.bottom) toc.scrollTop += row.bottom - box.bottom + line;
  };
  let waiting = false;
  const update = () => {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => {
      waiting = false;
      mark();
    });
  };
  for (const event of ["scroll", "resize", "hashchange", "load"]) addEventListener(event, update);
  update();
}

// A link to copy after each heading. It is a normal link too: following it
// puts the same address in the address bar, even when copying is not allowed.
const notice = document.createElement("div");
notice.className = "sr-only";
notice.setAttribute("role", "status");
document.body.append(notice);
for (const heading of headings) {
  const link = document.createElement("a");
  link.className = "anchor";
  link.href = `#${heading.id}`;
  link.title = "Copy link";
  link.setAttribute("aria-label", `Copy link to ${heading.textContent}`);
  let timer;
  link.addEventListener("click", async (event) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    try {
      await navigator.clipboard.writeText(link.href);
    } catch {
      notice.textContent = "Not copied. The link is in the address bar.";
      return;
    }
    notice.textContent = "Link copied";
    link.classList.add("copied");
    clearTimeout(timer);
    timer = setTimeout(() => {
      link.classList.remove("copied");
      notice.textContent = "";
    }, 1600);
  });
  heading.append(link);
}
