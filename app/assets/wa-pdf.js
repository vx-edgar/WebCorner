// WhatsApp's file viewer can't show PDFs in the Mac engine ("Couldn't open … Download file"). When it
// says so, press its Download file button for the user: WebPad then opens the PDF in its own viewer.
// shortcut: matches WhatsApp's English wording; in another language the user presses Download file.
(() => {
  if (window.top !== window || !/(^|\.)whatsapp\.com$/.test(location.hostname)) return;
  const pressed = new WeakSet();
  const look = () => {
    for (const b of document.querySelectorAll('button, [role="button"]')) {
      if (pressed.has(b) || b.textContent.trim() !== "Download file") continue;
      let box = b.parentElement;
      for (let i = 0; i < 4 && box && !/Couldn.t open/.test(box.textContent); i++) box = box.parentElement;
      if (!box || !/Couldn.t open/.test(box.textContent)) continue;
      pressed.add(b);
      window.ipc.postMessage('{"viewPdf":1}');
      b.click();
    }
  };
  let soon = 0;
  new MutationObserver(() => { if (!soon) soon = setTimeout(() => { soon = 0; look(); }, 300); })
    .observe(document, { childList: true, subtree: true });
})();
