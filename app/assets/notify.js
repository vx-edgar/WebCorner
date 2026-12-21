// Web notifications for pads. WebPad replaces the __driftNotify placeholder with true or false.
// shortcut: no push while the app is closed; pages must be running.
(() => {
  if (window.top !== window) return;
  const allowed = __driftNotify__;
  const post = (title, opts) => {
    if (!allowed) return;
    window.ipc.postMessage(JSON.stringify({ notify: { title: String(title || ""), body: String((opts && opts.body) || "") } }));
  };
  class WebPadNotification extends EventTarget {
    constructor(title, opts) {
      super();
      this.title = title; this.body = (opts && opts.body) || ""; this.onshow = null; this.onclick = null; this.onclose = null; this.onerror = null;
      post(title, opts);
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
