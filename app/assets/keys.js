// Ctrl+1..9 picks a tab, Ctrl+Shift+1..9 a pad (Cmd also works on macOS); 9 means the last, like Chrome.
(() => {
  if (!window.ipc || window.top !== window) return;
  addEventListener("keydown", e => {
    const m = /^Digit([1-9])$/.exec(e.code);
    if (!m || !(e.ctrlKey || e.metaKey) || e.altKey) return;
    e.preventDefault();
    e.stopPropagation();
    window.ipc.postMessage(JSON.stringify({ cmd: e.shiftKey ? "select_pad_index" : "select_tab_index", n: +m[1] }));
  }, true);
})();
