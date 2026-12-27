// A PDF WebPad's own downloader couldn't get (it needs the site's sign-in): the page fetches it and
// saves it for the PDF pad. Not a PDF after all, or not allowed: WebPad opens the address as a page.
(async () => {
  const url = __URL__, name = __NAME__;
  try {
    const r = await fetch(url, { credentials: "include" });
    const b = await r.blob();
    if (r.ok && (await b.slice(0, 1024).text()).includes("%PDF-")) {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(b);
      a.download = name;
      window.ipc.postMessage('{"viewPdf":1}');
      document.documentElement.append(a); a.click(); a.remove();
      setTimeout(() => URL.revokeObjectURL(a.href), 60000);
      return;
    }
  } catch (e) {}
  window.ipc.postMessage(JSON.stringify({ notPdf: url }));
})();
