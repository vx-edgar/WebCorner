// Tells WebPad where the user is on this page (address, scroll, video time), so their other computer
// can open it there; and puts the page at such a place (__wpPlace). Reports only what follows a real
// click, key or scroll, or a playing video: `acted` says which.
(() => {
  if (!window.ipc || window.top !== window) return;
  const COMMS = __WP_COMMS__;
  // Messengers whose address names the open chat. The rest of Comms reports only that it was used.
  const CHAT = /^https:\/\/(web\.telegram\.org\/|www\.instagram\.com\/direct\/)/;
  let acted = false, ever = false, last = "", box = null, stop = () => {};
  for (const e of ["pointerdown", "keydown", "wheel", "touchmove"])
    addEventListener(e, ev => { if (ev.isTrusted) { acted = ever = true; stop(); } }, { capture: true, passive: true });
  // The page, or the big scrolling part inside it (Gmail, Notion).
  addEventListener("scroll", e => {
    const t = e.target;
    if (t === document) box = null;
    else if (ever && t.clientHeight > innerHeight / 2) box = t;
  }, { capture: true, passive: true });
  const pathOf = el => {
    const parts = [];
    for (; el && el !== document.documentElement; el = el.parentElement) parts.unshift(`:nth-child(${[...el.parentElement?.children || []].indexOf(el) + 1})`);
    return ["html", ...parts].join(">");
  };
  const videos = () => [...document.querySelectorAll("video")].filter(v => Number.isFinite(v.duration) && v.duration > 30);
  setInterval(() => {
    const v = COMMS ? null : videos().filter(v => v.currentTime > 0).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
    if (!ever && !(v && !v.paused)) return;
    if (box && !box.isConnected) box = null;
    const place = COMMS
      ? { url: CHAT.test(location.href) ? location.href : "" }
      : { url: location.href, y: Math.round((box || document.scrollingElement)?.scrollTop || 0), el: box ? pathOf(box) : "", t: v ? Math.floor(v.currentTime) : 0, d: v ? v.duration : 0 };
    const now = JSON.stringify(place);
    if (!acted && now === last) return;
    window.ipc.postMessage(JSON.stringify({ place, acted }));
    acted = false; last = now;
  }, 1000);
  window.__wpPlace = p => {
    stop();
    const bare = u => u.split("#")[0];
    if (bare(p.url) !== bare(location.href)) return; // a sign-in page, say
    let tries = 0, settled = 0, sought = !p.t;
    // Pages build up over a few seconds and may jump back to the top: keep at it until it holds.
    const timer = setInterval(() => {
      let el = document.scrollingElement;
      try { if (p.el) el = document.querySelector(p.el); } catch {}
      if (el && Math.abs(el.scrollTop - p.y) > 2) { el.scrollTop = p.y; settled = 0; } else if (el) settled++;
      // Same length = the same video, not an ad before it.
      const v = sought ? null : videos().find(v => Math.abs(v.duration - p.d) < 1);
      if (v) { if (Math.abs(v.currentTime - p.t) > 2) v.currentTime = p.t; sought = true; }
      if ((settled > 5 && sought) || ++tries > 60) stop();
    }, 300);
    stop = () => clearInterval(timer);
  };
})();
