// Optional enhancement only. Every page reads fine without JavaScript.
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
