// YouTube without ads, in every frame (videos embedded in other sites too).
// 1. The ad schedule is taken out of the video's data before the player reads it, so no ad starts.
// 2. An ad that starts anyway is hidden, silenced and run to its end.
// 3. Ad boxes in the lists of videos are hidden.
// shortcut: YouTube may hold a video back for a moment instead of the ad, and changes its names now and
// then; compare with YouTube's part of uBlock Origin's quick-fixes list when ads come back.
(() => {
  if (!/(^|\.)youtube(-nocookie|kids)?\.com$/.test(location.hostname)) return;

  const clean = r => { if (r && typeof r === "object") { delete r.adPlacements; delete r.adSlots; delete r.playerAds; } };
  const prune = d => {
    try {
      if (!d || typeof d !== "object") return d;
      for (const o of Array.isArray(d) ? d : [d]) {
        clean(o); clean(o?.playerResponse);
        clean(o?.endpoint?.watchEndpoint?.unserializedPrefetchData?.playerResponse);
      }
      // Shorts: ads are entries of their own.
      const shorts = d.reelWatchSequenceResponse || d;
      if (Array.isArray(shorts.entries)) shorts.entries = shorts.entries.filter(e => !e?.command?.reelWatchEndpoint?.adClientParams?.isAd);
    } catch {}
    return d;
  };
  JSON.parse = new Proxy(JSON.parse, { apply: (f, t, a) => prune(Reflect.apply(f, t, a)) });
  Response.prototype.json = new Proxy(Response.prototype.json, { apply: (f, t, a) => Reflect.apply(f, t, a).then(prune) });
  // The first video's data is written into the page itself.
  let first;
  Object.defineProperty(window, "ytInitialPlayerResponse", { get: () => first, set: v => { first = prune(v); }, configurable: true, enumerable: true });

  let before = null; // the viewer's own sound and speed, put back after the ad
  const watch = e => {
    const v = e.target;
    const player = v instanceof HTMLVideoElement && v.closest(".html5-video-player");
    if (!player) return;
    if (!player.classList.contains("ad-showing")) {
      if (before?.v === v) { v.muted = before.muted; v.playbackRate = before.rate; before = null; }
      return;
    }
    if (before?.v !== v) before = { v, muted: v.muted, rate: v.playbackRate };
    v.muted = true;
    v.playbackRate = 16;
    // Jump only when this is surely the ad's own clip: an ad stitched into the video shares its timeline.
    let length = 0;
    try { length = +player.getPlayerResponse().videoDetails.lengthSeconds; } catch {}
    if (v.duration < length - 1 && v.currentTime < v.duration - 0.1) v.currentTime = v.duration;
    player.querySelector(".ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern")?.click();
  };
  for (const t of ["loadedmetadata", "playing", "timeupdate"]) document.addEventListener(t, watch, true);

  const css = new CSSStyleSheet();
  css.replaceSync(`.ad-showing video { opacity: 0 !important; } .ad-showing .video-ads { visibility: hidden !important; }
    ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-search-pyv-renderer, ytd-companion-slot-renderer, #masthead-ad,
    ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer), ad-slot-renderer, ytm-companion-slot,
    ytm-rich-item-renderer:has(> ad-slot-renderer) { display: none !important; }`);
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, css];
})();
