// macOS: WebPad's shortcuts from inside a page (Windows catches them in WebView2 itself).
// Cmd or Ctrl +1..9 tab, Option+1..9 pad, Cmd/Ctrl+T new tab, Cmd/Ctrl+W close tab.
(() => {
  if (!window.ipc || window.top !== window) return;
  addEventListener("keydown", e => {
    const m = /^(?:Digit|Key)([0-9A-Z])$/.exec(e.code);
    if (!m) return;
    const ctrl = e.ctrlKey || e.metaKey, alt = e.altKey;
    // Cmd+Z stays the page's undo; the app reopens a closed tab only when nothing is being typed.
    if (ctrl && !alt && m[1] === "Z" && !e.shiftKey) { window.ipc.postMessage('{"cmd":"reopen_closed_tab"}'); return; }
    if (e.shiftKey) { if (ctrl && !alt && m[1] === "T") { e.preventDefault(); window.ipc.postMessage('{"cmd":"reopen_closed_tab"}'); } return; }
    let cmd = null;
    if (/[1-9]/.test(m[1]) && ctrl !== alt) cmd = { cmd: ctrl ? "select_tab_index" : "select_pad_index", n: +m[1] };
    else if (ctrl && !alt && m[1] === "T") cmd = { cmd: "new_active_tab" };
    else if (ctrl && !alt && m[1] === "W") cmd = { cmd: "close_active_tab" };
    else if (ctrl && !alt && m[1] === "H") cmd = { cmd: "hibernate_active_tab" };
    if (!cmd) return;
    e.preventDefault();
    e.stopPropagation();
    window.ipc.postMessage(JSON.stringify(cmd));
  }, true);
})();
