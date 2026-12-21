// macOS: Cmd/Ctrl with + - 0 zooms the page like Chrome; WKWebView has no zoom keys of its own.
(() => {
  if (!window.ipc || window.top !== window) return;
  const DIR = { "=": 1, "+": 1, "-": -1, "_": -1, "0": 0 };
  addEventListener("keydown", e => {
    if (!(e.metaKey || e.ctrlKey) || e.altKey || !(e.key in DIR)) return;
    e.preventDefault();
    window.ipc.postMessage(JSON.stringify({ zoom: DIR[e.key] }));
  }, true);
})();
