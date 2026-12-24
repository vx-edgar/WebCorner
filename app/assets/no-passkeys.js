// macOS: WebPad is ad-hoc signed, and Apple only lets signed browsers use passkeys, so a passkey
// request just spins. Sites are told this browser has no passkey support at all (no
// PublicKeyCredential), so they pick a password or code from the start; a request made anyway fails at once.
(() => {
  try { delete window.PublicKeyCredential; } catch (e) {}
  try { Object.defineProperty(window, "PublicKeyCredential", { value: undefined, configurable: true }); } catch (e) {}
  const c = navigator.credentials;
  if (c) {
    const no = () => Promise.reject(new DOMException("Passkeys aren't available in WebPad.", "NotSupportedError"));
    for (const k of ["get", "create"]) {
      const orig = c[k] && c[k].bind(c);
      if (orig) c[k] = o => (o && o.publicKey ? no() : orig(o));
    }
  }
})();
