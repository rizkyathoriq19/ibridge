import { useEffect, useState } from "react";

const fallback = { accent: "#a6c8ff", tint: "#243650" };

export function useArtworkAccent(source: string | null | undefined) {
  const [palette, setPalette] = useState(fallback);
  useEffect(() => {
    let cancelled = false;
    setPalette(fallback);
    if (!source) return;
    const image = new Image();
    image.onload = () => {
      if (cancelled) return;
      try {
        const canvas = document.createElement("canvas");
        canvas.width = canvas.height = 40;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return;
        ctx.drawImage(image, 0, 0, 40, 40);
        const pixels = ctx.getImageData(0, 0, 40, 40).data;
        const bins = new Array<number>(12).fill(0);
        for (let i = 0; i < pixels.length; i += 4) {
          const r = pixels[i] / 255, g = pixels[i+1] / 255, b = pixels[i+2] / 255;
          const hi = Math.max(r,g,b), lo = Math.min(r,g,b), delta = hi-lo;
          if (pixels[i+3] < 200 || delta < .18 || hi < .22) continue;
          const h = ((hi === r ? (g-b)/delta : hi === g ? 2+(b-r)/delta : 4+(r-g)/delta)*60+360)%360;
          bins[Math.floor(h/30)] += delta * delta;
        }
        const weight = Math.max(...bins);
        if (weight < 4) return;
        const hue = bins.indexOf(weight)*30+15;
        setPalette({ accent: `hsl(${hue}, 78%, 79%)`, tint: `hsl(${hue}, 32%, 18%)` });
      } catch { /* neutral fallback */ }
    };
    image.src = source;
    return () => { cancelled = true; image.onload = null; };
  }, [source]);
  return palette;
}
