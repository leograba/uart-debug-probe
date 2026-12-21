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
