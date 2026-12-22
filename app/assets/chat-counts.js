// Comms dashboard breakdown: unread chats split into personal, groups and communities, plus the
// archived count, read off WhatsApp Web's and Messenger's chat lists every few seconds.
// shortcut: these apps render only the chats scrolled into view, so counts cover those; the
// markers below are the apps' own and need updating when one redesigns.
(() => {
  if (window.top !== window) return;
  const host = location.hostname;
  const num = t => { const m = /\d+/.exec(t || ""); return m ? +m[0] : 0; };
  const icons = row => [...row.querySelectorAll("[data-icon]")].map(e => e.getAttribute("data-icon")).join(" ");
  const readers = {
    whatsapp() {
      // Older layouts name the chat list #pane-side; newer ones only label it.
      const list = document.querySelector('#pane-side, [aria-label="Chat list" i], [aria-label*="chat list" i]');
      if (!list) return null;
      const c = { personal: 0, groups: 0, communities: 0, archived: 0 };
      for (const row of list.querySelectorAll('[role="listitem"], [role="row"]')) {
        const badge = row.querySelector('[aria-label*="unread" i]');
        // A chat marked unread by hand has the badge but no number: count it as one.
        const unread = badge ? num(badge.getAttribute("aria-label")) || num(badge.textContent) || 1 : 0;
        if (!unread) continue;
        const preview = (row.querySelector('span[dir="ltr"], span[dir="auto"]:last-of-type') || {}).textContent || "";
        if (/community/.test(icons(row))) c.communities += unread;
        else if (/group/.test(icons(row)) || /^[^:]{1,40}:\s/.test(preview)) c.groups += unread;
        else c.personal += unread;
      }
      const arch = [...document.querySelectorAll('button, [role="button"], div[tabindex]')].find(e => /^archived/i.test((e.textContent || "").trim()));
      if (arch) c.archived = num(arch.textContent.replace(/^archived/i, ""));
      return c;
    },
    messenger() {
      const list = document.querySelector('[role="navigation"] [role="grid"], [aria-label="Chats" i][role="grid"]');
      if (!list) return null;
      const c = { personal: 0, groups: 0 };
      for (const row of list.querySelectorAll('[role="row"]')) {
        // Unread rows carry a hidden "Unread message" label and a dot.
        if (!/unread/i.test(row.textContent || "") && !row.querySelector('[aria-label*="unread" i]')) continue;
        // Group chats show two stacked profile pictures, or a "Name: message" preview.
        const pics = row.querySelectorAll("img, svg image").length;
        if (pics > 1 || /(^|\n)[^:\n]{1,40}:\s/.test(row.innerText || "")) c.groups++;
        else c.personal++;
      }
      return c;
    },
  };
  const read = /(^|\.)web\.whatsapp\.com$/.test(host) ? readers.whatsapp : /(^|\.)messenger\.com$/.test(host) || (/(^|\.)facebook\.com$/.test(host) && location.pathname.startsWith("/messages")) ? readers.messenger : null;
  if (!read) return;
  let last = "";
  setInterval(() => {
    const c = read();
    if (!c) return;
    const s = JSON.stringify(c);
    if (s !== last) { last = s; window.ipc.postMessage(JSON.stringify({ chat_counts: c })); }
  }, 4000);
})();
