// Web notifications for pads. WebPad replaces the __driftNotify placeholder with true or false.
// shortcut: no push while the app is closed; pages must be running.
(() => {
  if (window.top !== window) return;
  const allowed = __driftNotify__;
  // Shown notifications by id, so a click in the notification center can run the page's own
  // onclick (that's what opens the right chat in WhatsApp, Telegram and others).
  const shown = new Map();
  let next = 1;
  const post = (title, opts, n) => {
    if (!allowed) return;
    const id = next++;
    if (n) { shown.set(id, n); if (shown.size > 50) shown.delete(shown.keys().next().value); }
    window.ipc.postMessage(JSON.stringify({ notify: { id, title: String(title || ""), body: String((opts && opts.body) || "") } }));
  };
  window.__webpadNotifyClick = id => {
    const n = shown.get(id);
    if (!n) return;
    const e = new Event("click", { cancelable: true });
    n.dispatchEvent(e);
    if (typeof n.onclick === "function") n.onclick.call(n, e);
  };
  class WebPadNotification extends EventTarget {
    constructor(title, opts) {
      super();
      this.title = title; this.body = (opts && opts.body) || ""; this.onshow = null; this.onclick = null; this.onclose = null; this.onerror = null;
      post(title, opts, this);
      setTimeout(() => { if (allowed && this.onshow) this.onshow(new Event("show")); }, 0);
    }
    close() {}
    static get permission() { return allowed ? "granted" : "denied"; }
    static requestPermission(cb) { const p = allowed ? "granted" : "denied"; if (cb) cb(p); return Promise.resolve(p); }
  }
  Object.defineProperty(window, "Notification", { value: WebPadNotification, configurable: true, writable: true });
  if (window.ServiceWorkerRegistration) {
    ServiceWorkerRegistration.prototype.showNotification = function (title, opts) { post(title, opts); return Promise.resolve(); };
  }
  if (navigator.permissions && navigator.permissions.query) {
    const q = navigator.permissions.query.bind(navigator.permissions);
    navigator.permissions.query = d => d && d.name === "notifications"
      ? Promise.resolve({ state: allowed ? "granted" : "denied", onchange: null })
      : q(d);
  }
})();
