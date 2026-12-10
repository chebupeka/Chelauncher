import { type CSSProperties, type PointerEvent, useEffect, useRef, useState } from "react";

/** One cuboid of the player: texture origin (u, v), size in skin pixels and its center in the model. */
type Part = { u: number; v: number; w: number; h: number; d: number; x: number; y: number; z?: number; overlay?: boolean; mirror?: boolean };

/**
 * Lays out the six faces of a Minecraft box. The texture of a w×h×d box at (u, v) is
 * top/bottom on the first row and right/front/left/back below them.
 */
function faces(part: Part, scale: number) {
  const { u, v, w, h, d } = part;
  return [
    { name: "front", x: u + d, y: v + d, fw: w, fh: h, transform: `translateZ(${d / 2 * scale}px)` },
    { name: "back", x: u + 2 * d + w, y: v + d, fw: w, fh: h, transform: `rotateY(180deg) translateZ(${d / 2 * scale}px)` },
    { name: "right", x: u, y: v + d, fw: d, fh: h, transform: `rotateY(-90deg) translateZ(${w / 2 * scale}px)` },
    { name: "left", x: u + d + w, y: v + d, fw: d, fh: h, transform: `rotateY(90deg) translateZ(${w / 2 * scale}px)` },
    { name: "top", x: u + d, y: v, fw: w, fh: d, transform: `rotateX(90deg) translateZ(${h / 2 * scale}px)` },
    { name: "bottom", x: u + d + w, y: v, fw: w, fh: d, transform: `rotateX(-90deg) translateZ(${h / 2 * scale}px)` },
  ];
}

function parts(slim: boolean, legacy: boolean): Part[] {
  const arm = slim ? 3 : 4;
  const armX = 4 + arm / 2;
  const base: Part[] = [
    { u: 0, v: 0, w: 8, h: 8, d: 8, x: 0, y: -12 },
    { u: 16, v: 16, w: 8, h: 12, d: 4, x: 0, y: -2 },
    { u: 40, v: 16, w: arm, h: 12, d: 4, x: -armX, y: -2 },
    { u: 0, v: 16, w: 4, h: 12, d: 4, x: -2, y: 10 },
    // Classic 64×32 skins have no left limbs; the game mirrors the right ones.
    legacy ? { u: 40, v: 16, w: arm, h: 12, d: 4, x: armX, y: -2, mirror: true } : { u: 32, v: 48, w: arm, h: 12, d: 4, x: armX, y: -2 },
    legacy ? { u: 0, v: 16, w: 4, h: 12, d: 4, x: 2, y: 10, mirror: true } : { u: 16, v: 48, w: 4, h: 12, d: 4, x: 2, y: 10 },
  ];
  const overlays: Part[] = legacy
    ? [{ u: 32, v: 0, w: 8, h: 8, d: 8, x: 0, y: -12, overlay: true }]
    : [
      { u: 32, v: 0, w: 8, h: 8, d: 8, x: 0, y: -12, overlay: true },
      { u: 16, v: 32, w: 8, h: 12, d: 4, x: 0, y: -2, overlay: true },
      { u: 40, v: 32, w: arm, h: 12, d: 4, x: -armX, y: -2, overlay: true },
      { u: 48, v: 48, w: arm, h: 12, d: 4, x: armX, y: -2, overlay: true },
      { u: 0, v: 32, w: 4, h: 12, d: 4, x: -2, y: 10, overlay: true },
      { u: 0, v: 48, w: 4, h: 12, d: 4, x: 2, y: 10, overlay: true },
    ];
  return [...base, ...overlays];
}

/** Rotating 3D preview of a skin; drag to turn it, as in the game's wardrobe screens. */
export function SkinViewer({ src: url, slim, scale = 4 }: { src: string; slim: boolean; scale?: number }) {
  const [legacy, setLegacy] = useState(false);
  const [yaw, setYaw] = useState(-30);
  const drag = useRef<{ x: number; yaw: number } | null>(null);
  const reducedMotion = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

  useEffect(() => {
    const image = new Image();
    image.onload = () => setLegacy(image.height * 2 === image.width);
    image.src = url;
  }, [url]);

  useEffect(() => {
    if (reducedMotion) return;
    let frame = 0;
    let last = performance.now();
    const spin = (now: number) => {
      if (!drag.current) setYaw(value => value + (now - last) * 0.03);
      last = now;
      frame = requestAnimationFrame(spin);
    };
    frame = requestAnimationFrame(spin);
    return () => cancelAnimationFrame(frame);
  }, [reducedMotion]);

  function start(event: PointerEvent<HTMLDivElement>) {
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, yaw };
  }
  function move(event: PointerEvent<HTMLDivElement>) {
    if (drag.current) setYaw(drag.current.yaw + (event.clientX - drag.current.x) * 0.8);
  }
  function end() { drag.current = null; }

  if (!url) return null;
  // The texture keeps its own resolution; positions are in 64-pixel skin units.
  const texture: CSSProperties = { backgroundImage: `url(${url})`, backgroundSize: `${64 * scale}px ${(legacy ? 32 : 64) * scale}px` };
  return <div className="skin-viewer" style={{ "--scale": scale } as CSSProperties} role="img" aria-label="Скин в 3D. Потяните, чтобы повернуть." onPointerDown={start} onPointerMove={move} onPointerUp={end} onPointerCancel={end}>
    <div className="skin-figure" style={{ transform: `rotateX(-12deg) rotateY(${yaw}deg)` }}>
      {parts(slim, legacy).map((part, index) => {
        const grow = part.overlay ? (part.w === 8 && part.h === 8 ? 1.125 : 1.08) : 1;
        return <div key={index} className="skin-part" style={{ transform: `translate3d(${part.x * scale}px, ${part.y * scale}px, ${(part.z ?? 0) * scale}px) scale3d(${part.mirror ? -grow : grow}, ${grow}, ${grow})` }}>
          {faces(part, scale).map(face => <div key={face.name} className="skin-face" style={{ ...texture, width: face.fw * scale, height: face.fh * scale, marginLeft: -face.fw * scale / 2, marginTop: -face.fh * scale / 2, backgroundPosition: `${-face.x * scale}px ${-face.y * scale}px`, transform: face.transform }} />)}
        </div>;
      })}
    </div>
  </div>;
}
