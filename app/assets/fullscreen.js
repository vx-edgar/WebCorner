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
    tell(false); // the page before this one may have left while its video was fullscreen
  }
  if (!POLY) return;
  let fs = null;
  const css = new CSSStyleSheet();
  // The :where part undoes the browser's own popover look, unless the site styles these itself.
  css.replaceSync(`:where(.wp-fs) { padding: 0; overflow: visible; color: inherit; }
    .wp-fs { position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; max-width: none !important;
    max-height: none !important; min-width: 0 !important; min-height: 0 !important; box-sizing: border-box !important; margin: 0 !important; border: 0 !important; z-index: 2147483647 !important; background-color: #000 !important; transform: none !important; }
    video.wp-fs { object-fit: contain !important; } html.wp-fs-on, html.wp-fs-on body { overflow: hidden !important; }`);
  const fire = el => { for (const t of ["fullscreenchange", "webkitfullscreenchange"]) (el.isConnected ? el : document).dispatchEvent(new Event(t, { bubbles: true, composed: true })); };
  // The site's own :fullscreen rules can't match the stand-in, so they follow its class.
  // shortcut: a stylesheet from another address can't be read; fetch those if a site's player looks wrong.
  const adapt = sheets => { for (const s of sheets) try { walk(s.cssRules); } catch {} };
  const walk = rules => { for (const r of rules) {
    if (/:(-webkit-full-screen|fullscreen)(?![\w-])/.test(r.selectorText || "")) r.selectorText = r.selectorText.replace(/:(-webkit-full-screen|fullscreen)(?![\w-])/g, ".wp-fs");
    if (r.cssRules) walk(r.cssRules);
  } };
  // As a popover it is above everything and not held in by a parent's transform or stacking, like the real thing.
  let popped = false;
  const raise = el => {
    popped = !!el.showPopover && !el.hasAttribute("popover") && !el.matches("dialog[open]");
    if (popped) try { el.setAttribute("popover", "manual"); el.showPopover(); } catch { el.removeAttribute("popover"); }
  };
  const lower = el => { el.classList.remove("wp-fs"); if (popped) el.removeAttribute("popover"); popped = false; };
  // A player taken out of the page ends its fullscreen.
  const gone = new MutationObserver(() => { if (fs && !fs.isConnected) exit(); });
  const enter = el => {
    if (fs === el) return;
    if (fs) lower(fs);
    fs = el;
    // The whole page already fills the window, and still has to scroll.
    if (el !== document.documentElement && el !== document.body) {
      const root = el.getRootNode();
      for (const r of new Set([document, root])) {
        adapt([...r.styleSheets, ...r.adoptedStyleSheets]);
        if (!r.adoptedStyleSheets.includes(css)) r.adoptedStyleSheets = [...r.adoptedStyleSheets, css];
      }
      el.classList.add("wp-fs"); document.documentElement.classList.add("wp-fs-on");
      raise(el);
    }
    gone.observe(document, { childList: true, subtree: true });
    if (!top) parent.postMessage({ wpFs: 1 }, "*");
    fire(el);
  };
  const exit = () => {
    const el = fs; if (!el) return;
    fs = null; gone.disconnect(); lower(el); document.documentElement.classList.remove("wp-fs-on");
    if (el.tagName === "IFRAME") try { el.contentWindow.postMessage({ wpFsExit: 1 }, "*"); } catch {}
    if (!top) parent.postMessage({ wpFs: 0 }, "*");
    fire(el);
  };
  // After the click, and one request per click, like the real thing: TED asks twice, which toggled it straight back.
  const soon = f => new Promise(done => setTimeout(() => { f(); done(); }));
  let asked = false;
  const req = function () {
    if (asked) return Promise.reject(new TypeError("Fullscreen was already asked for"));
    asked = true;
    return soon(() => { asked = false; enter(this); });
  };
  const quit = () => soon(exit);
  for (const n of ["requestFullscreen", "webkitRequestFullscreen", "webkitRequestFullScreen"]) Element.prototype[n] = req;
  for (const n of ["exitFullscreen", "webkitExitFullscreen", "webkitCancelFullScreen"]) Document.prototype[n] = quit;
  HTMLVideoElement.prototype.webkitEnterFullscreen = HTMLVideoElement.prototype.webkitEnterFullScreen = req;
  HTMLVideoElement.prototype.webkitExitFullscreen = HTMLVideoElement.prototype.webkitExitFullScreen = function () { exit(); };
  const get = (n, f, on = Document.prototype) => Object.defineProperty(on, n, { get: f, configurable: true });
  // Inside a component (shadow root), the page sees the component and the component sees the player.
  const seen = function () { let e = fs; while (e && e.getRootNode() !== this) e = e.getRootNode().host; return e || null; };
  for (const n of ["fullscreenElement", "webkitFullscreenElement", "webkitCurrentFullScreenElement"]) { get(n, seen); get(n, seen, ShadowRoot.prototype); }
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
