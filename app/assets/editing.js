// Tells Drift when a text field has focus, so the panel doesn't slide away mid-typing.
(() => {
  if (window.top !== window) return;
  const editable = e => e.target && e.target.matches && e.target.matches("input, textarea, [contenteditable], [contenteditable] *");
  addEventListener("focusin", e => { if (editable(e)) window.ipc.postMessage('{"editing":true}'); }, true);
  addEventListener("focusout", e => { if (editable(e)) window.ipc.postMessage('{"editing":false}'); }, true);
})();
