// Ctrl+1..9 picks a tab (Cmd also works on macOS), Alt/Option+1..9 a pad; 9 means the last, like Chrome.
// Ctrl+Alt (AltGr) is left alone: it types characters on many keyboards.
(() => {
  if (!window.ipc || window.top !== window) return;
  addEventListener("keydown", e => {
    const m = /^Digit([1-9])$/.exec(e.code);
    if (!m || e.shiftKey) return;
    const tab = (e.ctrlKey || e.metaKey) && !e.altKey;
    const pad = e.altKey && !e.ctrlKey && !e.metaKey;
    if (!tab && !pad) return;
    e.preventDefault();
    e.stopPropagation();
    window.ipc.postMessage(JSON.stringify({ cmd: tab ? "select_tab_index" : "select_pad_index", n: +m[1] }));
  }, true);
})();
