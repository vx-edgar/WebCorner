// A page WebPad brings back by itself (start, Restart, a reload after a crash or idle) stays quiet:
// sound or video that starts on its own in the first moments is paused until the user acts.
(() => {
  const until = __UNTIL__;
  let acted = false;
  for (const e of ["pointerdown", "keydown"]) addEventListener(e, (ev) => { if (ev.isTrusted) acted = true; }, true);
  addEventListener("play", (e) => {
    if (!acted && Date.now() < until && e.target instanceof HTMLMediaElement) e.target.pause();
  }, true);
})();
