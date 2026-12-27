// Tells WebPad when a text field has focus, so the panel doesn't slide away mid-typing.
(() => {
  // The last field typed into, for WebPad's idle check (unsent text keeps the page loaded).
  addEventListener("input", (e) => { if (e.isTrusted) window.__wpTyped = e.composedPath()[0]; }, true);
  if (!window.ipc) return;
  const TEXT = /^(text|search|email|url|tel|password|number|date|datetime-local|month|week|time)$/;
  const isText = el => {
    if (!el || !el.matches) return false;
    if (el.isContentEditable) return true;
    if (el.matches("textarea")) return true;
    return el.matches("input") && TEXT.test((el.type || "text").toLowerCase());
  };
  const send = on => window.ipc.postMessage(on ? '{"editing":true}' : '{"editing":false}');
  // composedPath()[0] sees through shadow DOM to the real field.
  addEventListener("focusin", e => { if (isText(e.composedPath()[0])) send(true); }, true);
  addEventListener("focusout", e => { if (isText(e.composedPath()[0])) send(false); }, true);
  // A click on the page closes WebPad's open menu.
  addEventListener("pointerdown", () => window.ipc.postMessage('{"pressed":true}'), true);
  addEventListener("pagehide", () => send(false));
})();
