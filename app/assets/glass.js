// Comms "glass": the messenger pages turn see-through over the window's Mica, Acrylic or glass,
// while message bubbles, menus and popups keep their own solid colors. It changes each app's own
// color variables rather than its layout, so most redesigns leave it working.
// shortcut: variable names are each app's own; when an app turns solid again after an update,
// add its new background variables to its line below.
(() => {
  if (window.top !== window) return;
  const host = location.hostname;
  const glass = "var(--webpad-glass)";
  const vars = names => names.map(n => `${n}: ${glass} !important;`).join(" ");
  const byApp = [
    [/whatsapp\.com$/, ["--app-background", "--app-background-stripe", "--panel-background", "--panel-header-background",
      "--conversation-panel-background", "--conversation-header-background", "--background-default", "--background-default-hover",
      "--compose-panel-background", "--rich-text-panel-background", "--intro-background", "--search-container-background"]],
    [/telegram\.org$/, ["--color-background", "--color-background-secondary", "--color-chat-hover", "--color-background-compact-menu"]],
    [/messenger\.com$/, ["--web-wash", "--surface-background", "--wash", "--primary-background", "--messenger-card-background"]],
    [/instagram\.com$/, ["--ig-primary-background", "--ig-secondary-background", "--ig-banner-background"]],
    [/teams\.(microsoft|live)\.com$/, ["--colorNeutralBackground1", "--colorNeutralBackground2", "--colorNeutralBackground3",
      "--colorNeutralBackground4", "--colorNeutralBackgroundCanvas", "--colorSubtleBackground"]],
  ];
  const app = byApp.find(([re]) => re.test(host));
  // Other sites added to Comms (Facebook...) stay as they are: guessing their colors made text unreadable.
  if (!app) return;
  // One WebPad look for every messenger: the same font, text, accent and bubble colors, set through
  // each app's own color variables (and Telegram's bubble element, which shares a variable with its panels).
  // shortcut: Messenger, Instagram and Teams bubbles aren't recolored (no stable variable found); check on real accounts.
  const skin = [
    [/whatsapp\.com$/, { "--incoming-background": "var(--wp-in)", "--outgoing-background": "var(--wp-out)", "--message-primary": "var(--wp-text)",
      "--primary": "var(--wp-text)", "--primary-strong": "var(--wp-text)", "--teal": "var(--wp-accent)", "--primary-title": "var(--wp-text)" },
      `.message-in .copyable-text, .message-out .copyable-text { font-family: var(--wp-font) !important; }`],
    [/telegram\.org$/, { "--color-text": "var(--wp-text)", "--color-primary": "var(--wp-accent)", "--color-background-own": "var(--wp-out)",
      "--color-background-own-selected": "var(--wp-out)", "--color-accent-own": "var(--wp-text)", "--color-message-meta-own": "var(--wp-dim)" },
      `.Message .message-content { --background-color: var(--wp-in) !important; } .Message.own .message-content { --background-color: var(--wp-out) !important; }`],
    [/messenger\.com$/, { "--primary-text": "var(--wp-text)", "--secondary-text": "var(--wp-dim)", "--accent": "var(--wp-accent)", "--primary-button-background": "var(--wp-accent)" }, ""],
    [/instagram\.com$/, { "--ig-primary-text": "var(--wp-text)", "--ig-secondary-text": "var(--wp-dim)", "--ig-primary-button": "var(--wp-accent)" }, ""],
    [/teams\.(microsoft|live)\.com$/, { "--colorNeutralForeground1": "var(--wp-text)", "--colorNeutralForeground2": "var(--wp-dim)",
      "--colorBrandBackground": "var(--wp-accent)", "--colorBrandForeground1": "var(--wp-accent)", "--colorBrandBackground2": "var(--wp-out)" }, ""],
  ].find(([re]) => re.test(host));
  const skinVars = skin ? Object.entries(skin[1]).map(([k, v]) => `${k}: ${v} !important;`).join(" ") : "";
  const css = `
    :root { --webpad-glass: rgba(255, 255, 255, 0.42); --wp-in: #ffffff; --wp-out: #d7f0eb; --wp-text: #1d1f23; --wp-dim: #6b707a; --wp-accent: #2f8f80;
      --wp-font: -apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
    @media (prefers-color-scheme: dark) { :root { --webpad-glass: rgba(18, 19, 23, 0.45); --wp-in: #2a2d33; --wp-out: #1f5f56; --wp-text: #e9eaee; --wp-dim: #9aa0aa; --wp-accent: #6fb3a8; } }
    body, input, textarea, button, [contenteditable], body *:not([class*="icon" i]):not(i):not(code):not(pre) { font-family: var(--wp-font) !important; }
    ${skin ? `:root, body, body[class], [data-theme], .fui-FluentProvider, .theme-dark, .theme-light { ${skinVars} } ${skin[2]}` : ""}
    html, body { background: transparent !important; }
    ${app ? `:root, body, body[class], [data-theme], .fui-FluentProvider, .theme-dark, .theme-light { ${vars(app[1])} }` : ""}`;
  // Names this page defines but the lists above miss (apps rename their variables): background-like
  // ones turn to glass, bubble-like ones take the WebPad bubble colors. Looked up again as the app loads.
  const guess = () => {
    const names = new Set();
    for (const el of [document.documentElement, document.body, document.querySelector("#app"), document.querySelector("[data-theme], .dark, .light")]) {
      if (!el) continue;
      const cs = getComputedStyle(el);
      for (let i = 0; i < cs.length; i++) if (cs[i].startsWith("--") && !cs[i].startsWith("--wp-") && !cs[i].startsWith("--webpad")) names.add(cs[i]);
    }
    const out = [];
    for (const n of names) {
      if (/-rgb$|shadow|border|icon|text|font|size|radius|spacing|width|height|duration|z-index/i.test(n)) continue;
      if (/outgoing|bubble.*(out|own|sent)|(own|sent|out).*bubble|message-out/i.test(n)) out.push(`${n}: var(--wp-out) !important;`);
      else if (/incoming|bubble.*(in|received)|(in|received).*bubble|message-in/i.test(n)) out.push(`${n}: var(--wp-in) !important;`);
      else if (/background|surface|panel|wash|canvas/i.test(n) && !/button|badge|hover|active|pressed|selected|unread|accent|brand|input|bubble|tooltip|menu|popup|modal|dropdown|toast/i.test(n)) out.push(`${n}: ${glass} !important;`);
    }
    return { css: out.length ? `:root, body, body[class], #app, [data-theme], .dark, .light { ${out.join(" ")} }` : "", count: names.size };
  };
  // Constructed style sheets aren't blocked by a page's Content-Security-Policy, unlike a <style> tag.
  const fixed = new CSSStyleSheet(), found = new CSSStyleSheet();
  fixed.replaceSync(css);
  const put = () => {
    const others = document.adoptedStyleSheets.filter(x => x !== fixed && x !== found);
    document.adoptedStyleSheets = [...others, fixed, found]; // last, so they win over the app's own sheets
  };
  let seen = -1, tries = 0;
  const refresh = () => {
    const g = guess();
    if (g.count !== seen) { seen = g.count; found.replaceSync(g.css); }
    put();
    if (++tries === 6) window.ipc && window.ipc.postMessage(JSON.stringify({ skin_probe: [...new Set([document.documentElement, document.body].filter(Boolean).flatMap(el => { const cs = getComputedStyle(el); const o = []; for (let i = 0; i < cs.length; i++) if (cs[i].startsWith("--")) o.push(cs[i] + ": " + cs.getPropertyValue(cs[i]).trim()); return o; }))].join("\n") }));
  };
  if (document.documentElement) put();
  document.addEventListener("DOMContentLoaded", refresh);
  window.addEventListener("load", refresh);
  setInterval(refresh, 5000);
})();
