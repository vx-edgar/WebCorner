// Light fingerprint protection (shields on): tiny per-site noise in canvas reads, generic hardware numbers.
// Partial by design: it must never break pages.
(() => {
  try {
    let seed = Number(sessionStorage.getItem("__drift_fp"));
    if (!seed) { seed = (crypto.getRandomValues(new Uint32Array(1))[0] >>> 0) || 1; sessionStorage.setItem("__drift_fp", String(seed)); }
    const rand = () => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return (seed >>> 0) / 4294967296; };
    const noisy = data => { for (let i = 0; i < data.length; i += 97) data[i] = data[i] ^ (rand() < 0.5 ? 1 : 0); return data; };

    const getImageData = CanvasRenderingContext2D.prototype.getImageData;
    CanvasRenderingContext2D.prototype.getImageData = function (...a) {
      const img = getImageData.apply(this, a); noisy(img.data); return img;
    };
    const withNoise = (canvas, fn) => {
      try {
        const ctx = canvas.getContext("2d");
        if (ctx && canvas.width && canvas.height) {
          const img = getImageData.call(ctx, 0, 0, canvas.width, canvas.height);
          const copy = document.createElement("canvas"); copy.width = canvas.width; copy.height = canvas.height;
          copy.getContext("2d").putImageData(new ImageData(noisy(img.data), img.width, img.height), 0, 0);
          return fn(copy);
        }
      } catch (_) {}
      return fn(canvas);
    };
    const toDataURL = HTMLCanvasElement.prototype.toDataURL;
    HTMLCanvasElement.prototype.toDataURL = function (...a) { return withNoise(this, c => toDataURL.apply(c, a)); };
    const toBlob = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (...a) { return withNoise(this, c => toBlob.apply(c, a)); };

    Object.defineProperty(Navigator.prototype, "hardwareConcurrency", { get: () => 4, configurable: true });
    if ("deviceMemory" in Navigator.prototype) Object.defineProperty(Navigator.prototype, "deviceMemory", { get: () => 8, configurable: true });
  } catch (_) {}
})();
