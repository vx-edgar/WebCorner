// Comms' Messenger tab is facebook.com/messages (messenger.com closed in 2026): on that page Facebook's
// own top bar is hidden, so the tab shows only the chats. The bar's height is zeroed on every element,
// because Facebook sets it again lower down and sizes the chats as 100vh minus it. Other Facebook pages stay whole.
// shortcut: relies on Facebook's banner role and --header-height variable; recheck if the bar comes back.
(() => {
  if (window.top !== window || !/(^|\.)facebook\.com$/.test(location.hostname)) return;
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`html.wp-msgs div[role="banner"] { display: none !important; } html.wp-msgs, html.wp-msgs * { --header-height: 0px !important; }`);
  const check = () => {
    document.documentElement.classList.toggle("wp-msgs", location.pathname.startsWith("/messages"));
    if (!document.adoptedStyleSheets.includes(sheet)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  };
  // Facebook changes pages without reloading: tell WebPad where the tab is now, so the Messenger tab
  // saves its chat and comes back from the feed (closing a video lands there).
  let last = location.href;
  const moved = () => { if (location.href !== last) { last = location.href; window.ipc.postMessage(JSON.stringify({ pageUrl: last })); } };
  // A reel or video opened from a chat plays in this tab (Edgar), not in the Links pad; Esc or
  // Facebook's own X comes back to the chat (the feed bounces back to it in WebPad).
  const video = u => { try { const x = new URL(u, location.href);
    return /(^|\.)facebook\.com$/.test(x.hostname) && /^\/(reels?|watch|share\/[rv])\/|\/videos\//.test(x.pathname) || x.hostname === "fb.watch"; } catch { return false; } };
  const here = u => { sessionStorage.wpFromChat = "1"; location.assign(new URL(u, location.href).href); };
  const open = window.open;
  window.open = function (u, ...rest) { if (location.pathname.startsWith("/messages") && u && video(u)) { here(u); return null; } return open.call(this, u, ...rest); };
  document.addEventListener("click", e => {
    const a = e.target.closest && e.target.closest("a[href]");
    if (a && location.pathname.startsWith("/messages") && video(a.href) && !e.ctrlKey && !e.metaKey) { e.preventDefault(); e.stopImmediatePropagation(); here(a.href); }
  }, true);
  document.addEventListener("keydown", e => {
    if (e.key === "Escape" && sessionStorage.wpFromChat && !location.pathname.startsWith("/messages")) { e.preventDefault(); history.back(); }
  }, true);
  setInterval(() => { check(); moved(); if (location.pathname.startsWith("/messages")) delete sessionStorage.wpFromChat; }, 1000);
  document.addEventListener("DOMContentLoaded", check);
})();
