// Video fullscreen. Every platform: the top page tells WebPad when it enters or leaves fullscreen, and
// WebPad grows the window and this page to the whole screen. macOS: the engine's own fullscreen opens a
// window of its own, under the always-on-top panel, so pages get a stand-in here that fills the page
// instead (in every frame; a player in an embedded frame asks its parent frames to fill too).
(() => {
  const POLY = __WP_POLY__;
  const top = window.top === window;
  const tell = on => { try { window.ipc.postMessage(JSON.stringify({ fullscreen: on })); } catch {} };
  if (top) {
    let was = false;
    const ch = () => { const on = !!(document.fullscreenElement || document.webkitFullscreenElement); if (on !== was) { was = on; tell(on); } };
    document.addEventListener("fullscreenchange", ch); document.addEventListener("webkitfullscreenchange", ch);
  }
  if (!POLY) return;
  let fs = null;
  const css = new CSSStyleSheet();
  css.replaceSync(`.wp-fs { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; max-width: none !important;
    max-height: none !important; margin: 0 !important; border: 0 !important; z-index: 2147483647 !important; background-color: #000 !important; transform: none !important; }
    video.wp-fs { object-fit: contain !important; } html.wp-fs-on, html.wp-fs-on body { overflow: hidden !important; }`);
  const fire = el => { for (const t of ["fullscreenchange", "webkitfullscreenchange"]) el.dispatchEvent(new Event(t, { bubbles: true, composed: true })); };
  const enter = el => {
    if (fs === el) return;
    if (fs) fs.classList.remove("wp-fs");
    fs = el;
    if (!document.adoptedStyleSheets.includes(css)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, css];
    el.classList.add("wp-fs"); document.documentElement.classList.add("wp-fs-on");
    if (!top) parent.postMessage({ wpFs: 1 }, "*");
    fire(el);
  };
  const exit = () => {
    const el = fs; if (!el) return;
    fs = null; el.classList.remove("wp-fs"); document.documentElement.classList.remove("wp-fs-on");
    if (el.tagName === "IFRAME") try { el.contentWindow.postMessage({ wpFsExit: 1 }, "*"); } catch {}
    if (!top) parent.postMessage({ wpFs: 0 }, "*");
    fire(el);
  };
  const req = function () { enter(this); return Promise.resolve(); };
  const quit = () => { exit(); return Promise.resolve(); };
  for (const n of ["requestFullscreen", "webkitRequestFullscreen", "webkitRequestFullScreen"]) Element.prototype[n] = req;
  for (const n of ["exitFullscreen", "webkitExitFullscreen", "webkitCancelFullScreen"]) Document.prototype[n] = quit;
  HTMLVideoElement.prototype.webkitEnterFullscreen = HTMLVideoElement.prototype.webkitEnterFullScreen = req;
  HTMLVideoElement.prototype.webkitExitFullscreen = HTMLVideoElement.prototype.webkitExitFullScreen = function () { exit(); };
  const get = (n, f) => Object.defineProperty(Document.prototype, n, { get: f, configurable: true });
  get("fullscreenElement", () => fs); get("webkitFullscreenElement", () => fs); get("webkitCurrentFullScreenElement", () => fs);
  get("webkitIsFullScreen", () => !!fs); get("fullscreen", () => !!fs);
  get("fullscreenEnabled", () => true); get("webkitFullscreenEnabled", () => true); get("webkitFullScreenKeyboardInputAllowed", () => true);
  window.addEventListener("message", e => {
    const d = e.data;
    if (d && d.wpFsExit) { exit(); return; }
    if (!d || d.wpFs === undefined) return;
    const f = [...document.querySelectorAll("iframe")].find(f => f.contentWindow === e.source);
    if (!f) return;
    if (d.wpFs) enter(f); else if (fs === f) exit();
  });
  document.addEventListener("keydown", e => { if (e.key === "Escape" && fs) { e.preventDefault(); e.stopImmediatePropagation(); exit(); } }, true);
})();
