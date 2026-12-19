"use strict";
const byId = id => document.getElementById(id);
const screenNode = byId("screen");
const term = new Terminal({
  cursorBlink: true, fontSize: 15, scrollback: 10000,
  fontFamily: '"DejaVu Sans Mono", monospace',
  theme: {background: "#0a1017", foreground: "#e4eaf2", cursor: "#65e6bf"}
});
const fit = new FitAddon.FitAddon();
term.loadAddon(fit);
term.open(screenNode);
new ResizeObserver(() => fit.fit()).observe(screenNode);
const encoder = new TextEncoder();
const toggle = byId("toggle");
let socket, writable = false, rx = 0, tx = 0, log = [], size = 0;
function count() {
  byId("rx").textContent = "RX " + rx.toLocaleString() + " B";
  byId("tx").textContent = "TX " + tx.toLocaleString() + " B";
}
function connect() {
  const state = byId("state");
  state.textContent = "Connecting…";
  toggle.disabled = true;
  socket = new WebSocket("ws://" + location.host + "/stream");
  socket.binaryType = "arraybuffer";
  socket.onopen = () => socket.send(location.hash.slice(1));
  socket.onmessage = ({data}) => {
    if (typeof data === "string") {
      const info = JSON.parse(data);
      writable = !info.monitor;
      term.options.disableStdin = !writable;
      byId("port").textContent = "UART" + info.uart;
      byId("mode").textContent = writable ? info.baud + " baud · 8N1 · Read / write" : "Read only · Follows UART settings";
      byId("hint").textContent = "RFC 2217 over TLS · Last 4 MiB logged";
      state.textContent = "Connected";
      state.dataset.live = "true";
      toggle.textContent = "Disconnect";
      toggle.disabled = false;
      fit.fit();
      term.focus();
      return;
    }
    term.write(new Uint8Array(data));
    rx += data.byteLength;
    count();
    log.push(data);
    size += data.byteLength;
    while (size > 4194304) size -= log.shift().byteLength;
  };
  socket.onclose = e => {
    writable = false;
    state.dataset.live = "false";
    state.textContent = "Disconnected";
    byId("hint").textContent = e.reason || "Session ended";
    toggle.textContent = "Reconnect";
    toggle.disabled = false;
  };
}
term.onData(text => {
  if (!writable || socket.readyState !== WebSocket.OPEN) return;
  const bytes = encoder.encode(text);
  for (let pos = 0; pos < bytes.length; pos += 4096) socket.send(bytes.subarray(pos, pos + 4096));
  tx += bytes.length;
  count();
});
toggle.onclick = () => socket.readyState === WebSocket.CLOSED ? connect() : socket.close();
byId("clear").onclick = () => { term.clear(); log = []; size = 0; term.focus(); };
byId("save").onclick = () => {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob(log));
  a.download = byId("port").textContent + ".log";
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
};
connect();
