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
  setInterval(() => { check(); moved(); }, 1000);
  document.addEventListener("DOMContentLoaded", check);
})();
