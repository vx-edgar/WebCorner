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
      "--conversation-panel-background", "--conversation-header-background", "--background-default",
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
    :root { --webpad-glass: rgba(255, 255, 255, 0.1); --wp-in: #ffffff; --wp-out: #dcdcdc; --wp-text: #1d1f23; --wp-dim: #6b707a; --wp-accent: #1f1f1f; --wp-solid: #f3f3f3;
      --wp-font: -apple-system, BlinkMacSystemFont, "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
    @media (prefers-color-scheme: dark) { :root { --webpad-glass: rgba(0, 0, 0, 0.08); --wp-in: #1f1f1f; --wp-out: #48484a; --wp-text: #f0f0f0; --wp-dim: #a6a6a6; --wp-accent: #f2f2f2; --wp-solid: #141414; } }
    body, input, textarea, button, [contenteditable], body *:not([class*="icon" i]):not(i):not(code):not(pre) { font-family: var(--wp-font) !important; }
    ${skin ? `:root, body, body[class], [data-theme], .fui-FluentProvider, .theme-dark, .theme-light { ${skinVars} } ${skin[2]}` : ""}
    html, body { background: transparent !important; }
    ${/Windows/.test(navigator.userAgent) ? "html { background: rgba(246, 246, 246, var(--wp-tint, .65)) !important; } @media (prefers-color-scheme: dark) { html { background: rgba(0, 0, 0, var(--wp-tint, .65)) !important; } } /* the panel's own layer (chrome.html --t) isn't behind pages there */" : ""}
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
  // Apps that paint their panels with hashed or literal colors (WhatsApp's newer UI) slip past the
  // variable lists, so big solid areas found on screen are turned to glass too. Bubbles, menus and
  // dialogs are small or marked, so they keep their colors.
  const solid = c => { const m = c.match(/[\d.]+/g); return m && (m.length < 4 || +m[3] > 0.9); };
  const big = (e, W, H) => { const r = e.getBoundingClientRect(); return r.width * r.height >= W * H * 0.06; };
  // Hit-testing skips elements with pointer-events: none, which WhatsApp sets on the list left under a
  // drawer; for the length of one check every element counts.
  const hits = new CSSStyleSheet(); hits.replaceSync("* { pointer-events: auto !important; }");
  let seeThrough = new Set();
  const paint = () => {
    const W = innerWidth, H = innerHeight, done = new Set();
    seeThrough = new Set();
    const before = [...document.adoptedStyleSheets]; // a copy: the property is a live array
    document.adoptedStyleSheets = [...before, hits];
    try { paintAll(W, H, done); overSide(); } finally { document.adoptedStyleSheets = before; }
  };
  // WhatsApp: anything big laid over the chat list or the open chat (Status, Channels, Communities,
  // Settings...) turns solid, whatever it is called or built from, so what's under it never shows
  // through. Only the conversation itself, bubbles and dialogs keep their own look. Each area's last
  // place is kept for when WhatsApp hides it under the pane.
  const boxes = {}; let overs = new Set();
  const overSide = () => {
    if (!/whatsapp\.com$/.test(host)) return;
    const now = new Set();
    for (const id of ["side", "main"]) {
      const el = document.getElementById(id);
      if (el && el.offsetWidth) boxes[id] = el.getBoundingClientRect();
      const r = boxes[id]; if (!r) continue;
      const area = r.width * r.height;
      for (const fx of [0.2, 0.5, 0.8]) for (const fy of [0.15, 0.5, 0.85])
        for (const e of document.elementsFromPoint(r.left + fx * r.width, r.top + fy * r.height)) {
          if (e === document.documentElement || e === document.body) continue;
          if (el && (e === el || el.contains(e))) break; // reached the area itself: the rest is under it
          if (["side", "main"].some(k => { const o = document.getElementById(k); return o && e.contains(o); })) continue;
          if (e.closest('[role="dialog"], [role="menu"], [role="application"] ul')) continue;
          // Not an empty or invisible layer laid over everything (WhatsApp keeps some for drops and toasts).
          if (!e.textContent.trim() && !e.querySelector("img, svg, canvas, video")) continue;
          if (e.checkVisibility && !e.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
          const b = e.getBoundingClientRect();
          if (b.width * b.height >= area * 0.3) now.add(e);
        }
    }
    for (const e of now) if (!e.style.getPropertyValue("--wp-over")) { e.style.setProperty("background-color", "var(--wp-solid)", "important"); e.style.setProperty("--wp-over", "1"); }
    for (const e of overs) if (!now.has(e)) {
      e.style.removeProperty("--wp-over");
      if (e.style.getPropertyValue("--wp-painted")) e.style.setProperty("background-color", glass, "important"); else e.style.removeProperty("background-color");
    }
    overs = now;
  };
  const paintAll = (W, H, done) => {
    // The rows at 20px from the top and bottom catch thin header and footer bars on tall windows.
    const ys = [20, ...Array.from({ length: 10 }, (_, i) => (0.05 + i * 0.1) * H), H - 20];
    for (let x = 0.05; x < 1; x += 0.1) for (const y of ys) {
      const stack = document.elementsFromPoint(x * W, y);
      for (const e of stack) {
        if (done.has(e) || e === document.documentElement || e === document.body) continue;
        done.add(e);
        if (e.closest('[role="dialog"], [role="menu"], [role="application"] [role="listbox"], [data-animate-modal-popup], .message-in, .message-out, button, input, textarea, #side')) continue;
        if (!big(e, W, H)) continue;
        const cs = getComputedStyle(e);
        if (cs.backgroundColor !== "rgba(0, 0, 0, 0)" && solid(cs.backgroundColor) && !e.style.getPropertyValue("--wp-painted") && !e.style.getPropertyValue("--wp-over")) {
          e.style.setProperty("background-color", glass, "important"); e.style.setProperty("--wp-painted", "1");
        }
        // Chat wallpaper doodles: a picture on a big area.
        if (cs.backgroundImage.startsWith("url(")) e.style.setProperty("background-image", "none", "important");
      }
      // Also thin bars made see-through by the app's glassed variables (a file viewer's top bar).
      for (const e of stack) if (big(e, W, H) || !solid(getComputedStyle(e).backgroundColor)) seeThrough.add(e);
    }
    // A see-through panel over other content (WhatsApp's Status, Channels or Communities pane sliding
    // over the chat list) shows that content through it. Found by layout, not hit-testing: a big
    // see-through element whose box, or an ancestor's, sits on a visible sibling's box turns solid,
    // and goes back to glass once nothing is under it.
    const shown = el => {
      if (el.checkVisibility) return el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
      const cs = getComputedStyle(el); return cs.visibility !== "hidden" && +cs.opacity > 0;
    };
    const overlap = (a, b) => Math.max(0, Math.min(a.right, b.right) - Math.max(a.left, b.left)) * Math.max(0, Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top));
    for (const e of seeThrough) {
      const bg = getComputedStyle(e).backgroundColor;
      const made = !!e.style.getPropertyValue("--wp-made-solid");
      if (!made && (bg === "rgba(0, 0, 0, 0)" || solid(bg))) continue;
      const r = e.getBoundingClientRect();
      let over = false;
      for (let a = e; a && a !== document.body && !over; a = a.parentElement) {
        for (const s of a.parentElement ? a.parentElement.children : []) {
          if (s === a || !shown(s)) continue;
          // Only a sibling that draws something counts, not an empty layer laid over everything.
          if (getComputedStyle(s).backgroundColor === "rgba(0, 0, 0, 0)" && !s.textContent.trim() && !s.querySelector("img, svg, canvas")) continue;
          if (overlap(r, s.getBoundingClientRect()) > r.width * r.height * 0.3) { over = true; break; }
        }
      }
      if (over && !made) { e.style.setProperty("background-color", "var(--wp-solid)", "important"); e.style.setProperty("--wp-made-solid", "1"); }
      else if (!over && made) {
        e.style.removeProperty("--wp-made-solid");
        if (e.style.getPropertyValue("--wp-painted")) e.style.setProperty("background-color", glass, "important");
        else e.style.removeProperty("background-color");
      }
    }
  };
  // WhatsApp's Status, Channels and Communities panes slide over the chat list with no background of
  // their own, so the chats showed through. While one is open (its title is on screen, on the left),
  // the chat list under it is hidden: nothing left to show through, whatever the panes are built from.
  // shortcut: matches WhatsApp's English titles and its #side / #pane-side ids; recheck if it comes back.
  const drawer = new CSSStyleSheet();
  // WhatsApp's chat list and its right-click menus stay solid (Edgar's pick); only the open conversation is glass.
  drawer.replaceSync(`html.wp-drawer #side, html.wp-drawer #pane-side { visibility: hidden !important; }
    #side { background-color: var(--wp-solid) !important; }
    [role="menu"], [role="application"] ul { background-color: var(--wp-solid) !important; }
    /* The open chat stands out in the list (Edgar): WhatsApp's own highlight was lost in the restyle. */
    #pane-side [aria-selected="true"] { background: linear-gradient(90deg, color-mix(in srgb, var(--wp-accent) 16%, transparent), transparent 70%) !important; border-radius: 0 !important; }`);
  const DRAWERS = new Set(["Status", "Channels", "Communities"]);
  const drawers = () => {
    if (!/whatsapp\.com$/.test(host)) return;
    const open = [...document.querySelectorAll("h1, h2, header span[title]")].some(h => {
      if (!DRAWERS.has(h.textContent.trim())) return false;
      const r = h.getBoundingClientRect();
      return r.width > 0 && r.left < innerWidth / 2 && (!h.checkVisibility || h.checkVisibility({ opacityProperty: true, visibilityProperty: true }));
    });
    document.documentElement.classList.toggle("wp-drawer", open);
    if (!document.adoptedStyleSheets.includes(drawer)) document.adoptedStyleSheets = [...document.adoptedStyleSheets, drawer];
  };
  // Panels slide in on clicks: check again soon after the page changes, not only on the timer.
  // Each check restyles the whole page, so it waits for the page to go quiet (0.6 s without changes,
  // at most every 3 s): while WhatsApp loads and syncs it changes constantly, and checking on every
  // change slowed its start down (Edgar: minutes on a busy Mac).
  let soon = 0, last = 0;
  new MutationObserver(() => {
    clearTimeout(soon);
    soon = setTimeout(() => { if (Date.now() - last < 3000) return; last = Date.now(); paint(); drawers(); }, 600);
  }).observe(document, { childList: true, subtree: true });
  let seen = -1;
  const refresh = () => {
    paint();
    drawers();
    const g = guess();
    if (g.count !== seen) { seen = g.count; found.replaceSync(g.css); }
    put();
  };
  if (document.documentElement) put();
  document.addEventListener("DOMContentLoaded", refresh);
  window.addEventListener("load", refresh);
  setInterval(() => { if (Date.now() - last >= 3000) { last = Date.now(); refresh(); } }, 4000);
})();
