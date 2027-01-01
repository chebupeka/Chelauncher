import { useLayoutEffect, useRef } from "react";
import { black, glint, starField } from "./cel";
import { bodyArt, moon, wisp, loadArt } from "./art";
import { useAppearance } from "./appearance";
import { themes, type Theme } from "./theme";

function paint(canvas: HTMLCanvasElement, seed: string, theme: Theme, w: number, h: number, time: number) {
  if (!w || !h) return;
  const ratio = Math.min(1.75, devicePixelRatio, Math.sqrt(900_000/(w*h)));
  if (canvas.width!==Math.round(w*ratio)) canvas.width = Math.round(w*ratio);
  if (canvas.height!==Math.round(h*ratio)) canvas.height = Math.round(h*ratio);
  const p = canvas.getContext("2d", { alpha: false });
  if (!p) return;
  p.setTransform(canvas.width/w,0,0,canvas.height/h,0,0);
  p.fillStyle = black;
  p.fillRect(0,0,w,h);
  let hash = 0;
  for (const char of seed) hash = (hash*31 + char.charCodeAt(0)) >>> 0;
  hash = Math.imul(hash ^ (hash >>> 16), 0x45d9f3b) >>> 0;
  const tick = time+hash%32;
  const variant = ((hash>>>12)+themes[theme].route)%4;
  const reversed = !!(hash&16);
  const radius = Math.min(h*.50,w*.215);
  const x = w*(w>h*4 ? .71 : .68);
  const y = h*(reversed ? .46 : .395)+radius*.055*Math.sin(tick*.75);
  p.save();
  p.translate(w/2,h/2);
  starField(p,w,h,.86,tick);
  p.restore();
  p.translate(x,y);
  if (reversed) p.scale(-1,1);
  p.save();
  p.rotate(-.07-(hash>>>4)%12*.023+.081*Math.sin(tick*.55));
  moon(p,variant,radius,theme);
  p.restore();
  p.save();
  p.translate((-1.65+.135*Math.sin(tick*.75))*radius,(-.34+.238*Math.cos(tick*.75))*radius);
  p.rotate(.15*Math.cos(tick));
  moon(p,(variant+3)%4,.22*radius,theme);
  p.restore();
  glint(p,1.3*radius,-.28*radius,radius*(.074+.028*Math.sin(tick*2.7)),themes[theme].star);
  p.translate((.24+.24*Math.cos(tick*.56))*radius,(.89+.084*Math.sin(tick*.63))*radius);
  p.rotate(.02*Math.cos(tick));
  wisp(p,(hash>>>4)%4,radius*3.1,theme);
}

// Only collections with no custom cover use the planets from the flight.
// Release the backing stores of offscreen cards in large libraries.
export function BodyArt({ seed }: { seed: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const { theme } = useAppearance();
  useLayoutEffect(() => {
    const canvas = ref.current!;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)");
    let active = true, visible = false, frame = 0, last = -Infinity;
    let w = 0, h = 0;
    function draw(now: number) {
      frame = 0;
      if (!active || !visible || document.hidden) return;
      if (now-last >= 1000/18-1) {
        paint(canvas,seed,theme,w,h,reduce.matches ? 0 : now/1000);
        last = now;
      }
      if (!reduce.matches) frame = requestAnimationFrame(draw);
    }
    function refresh() {
      cancelAnimationFrame(frame);
      last = -Infinity;
      if (active && visible && !document.hidden) frame=requestAnimationFrame(draw);
    }
    const size = new ResizeObserver(([entry]) => {
      w = entry.contentRect.width;
      h = entry.contentRect.height;
      refresh();
    });
    const visibility = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (visible) size.observe(canvas);
      else {
        cancelAnimationFrame(frame);
        size.unobserve(canvas);
        canvas.width = canvas.height = 1;
      }
    });
    reduce.addEventListener("change",refresh);
    document.addEventListener("visibilitychange",refresh);
    void loadArt(bodyArt(theme)).then(() => { if (active) visibility.observe(canvas); });
    return () => {
      active = false;
      cancelAnimationFrame(frame);
      reduce.removeEventListener("change",refresh);
      document.removeEventListener("visibilitychange",refresh);
      visibility.disconnect();
      size.disconnect();
    };
  },[seed,theme]);
  return <canvas ref={ref} className="card-art orbit-cover" width={1} height={1} aria-hidden="true" />;
}
