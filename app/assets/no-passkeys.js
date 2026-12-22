// macOS: WebPad is ad-hoc signed, and Apple only lets signed browsers use passkeys, so a passkey
// request just spins. Telling sites passkeys aren't here makes them offer a password or code instead.
(() => {
  const no = () => Promise.reject(new DOMException("Passkeys aren't available in WebPad.", "NotAllowedError"));
  const pkc = window.PublicKeyCredential;
  if (pkc) {
    pkc.isUserVerifyingPlatformAuthenticatorAvailable = () => Promise.resolve(false);
    pkc.isConditionalMediationAvailable = () => Promise.resolve(false);
    if (pkc.getClientCapabilities) pkc.getClientCapabilities = () => Promise.resolve({});
  }
  const c = navigator.credentials;
  if (c) {
    for (const k of ["get", "create"]) {
      const orig = c[k] && c[k].bind(c);
      if (orig) c[k] = o => (o && o.publicKey ? no() : orig(o));
    }
  }
})();
