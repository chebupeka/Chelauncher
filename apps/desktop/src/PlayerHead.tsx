import { type CSSProperties, useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { launcherApi, type Profile } from "./api";
import steveSkin from "./assets/skins/steve.png";
import alexSkin from "./assets/skins/alex.png";

/* Skins are fetched once per profile and skin id, then shared by every head and preview. */
const skins = new Map<string, number[] | null>();
const loading = new Set<string>();
const listeners = new Set<() => void>();
const skinKey = (profile: Profile) => `${profile.profileId}:${profile.skinId ?? ""}`;
function emit() { listeners.forEach(listener => listener()); }
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }

/** Stores a skin the player just uploaded so heads update without another round trip. */
export function rememberSkin(profile: Profile, png: number[] | null) { skins.set(skinKey(profile), png); emit(); }

export function useSkin(profile: Profile | undefined): number[] | null {
  const key = profile?.skinId ? skinKey(profile) : "";
  const png = useSyncExternalStore(subscribe, () => key ? skins.get(key) : undefined);
  useEffect(() => {
    if (!profile?.skinId || skins.has(key) || loading.has(key)) return;
    loading.add(key);
    launcherApi.getProfileSkin(profile.profileId)
      .then(bytes => skins.set(key, bytes))
      .catch(() => skins.set(key, null))
      .finally(() => { loading.delete(key); emit(); });
  }, [key]);
  return png ?? null;
}

/** Object URL for a skin, or Mojang's own Steve (wide arms) or Alex (slim arms) while there is none. */
export function useSkinUrl(png: number[] | null, slim = false) {
  const url = useMemo(() => png ? URL.createObjectURL(new Blob([new Uint8Array(png)], { type: "image/png" })) : null, [png]);
  useEffect(() => () => { if (url) URL.revokeObjectURL(url); }, [url]);
  return url ?? (slim ? alexSkin : steveSkin);
}

/** The six faces of an 8×8×8 head box, as in SkinViewer. */
function headFaces(u: number, half: number) {
  return [
    { name: "front", x: u + 8, y: 8, transform: `translateZ(${half}px)` },
    { name: "back", x: u + 24, y: 8, transform: `rotateY(180deg) translateZ(${half}px)` },
    { name: "right side", x: u, y: 8, transform: `rotateY(-90deg) translateZ(${half}px)` },
    { name: "left side", x: u + 16, y: 8, transform: `rotateY(90deg) translateZ(${half}px)` },
    { name: "top", x: u + 8, y: 0, transform: `rotateX(90deg) translateZ(${half}px)` },
    { name: "bottom", x: u + 16, y: 0, transform: `rotateX(-90deg) translateZ(${half}px)` },
  ];
}

/* Turned to a corner and with its hat on, a cube this share of the box still fits inside it. */
const EDGE = .56;

/** The player's head in 3D; it turns to follow the mouse anywhere in the window but never leaves its size×size box. */
export function PlayerHead({ profile, size = 34, className = "" }: { profile?: Profile; size?: number; className?: string }) {
  const url = useSkinUrl(useSkin(profile), profile?.skinModel === "SLIM");
  const cube = useRef<HTMLDivElement>(null);
  const edge = Math.round(size * EDGE);
  // Pushed back by the hat's half depth, the head's front rests on the screen, so perspective only ever shrinks it.
  const depth = edge * 1.125 / 2;

  useEffect(() => {
    const element = cube.current;
    if (!element) return;
    const pose = (pitch: number, yaw: number) => `translateZ(${-depth}px) rotateX(${pitch}deg) rotateY(${yaw}deg)`;
    if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) { element.style.transform = pose(0, 0); return; }
    let target = { yaw: -18, pitch: -8 };
    let current = { ...target };
    let frame = 0;
    const step = () => {
      current = { yaw: current.yaw + (target.yaw - current.yaw) * .16, pitch: current.pitch + (target.pitch - current.pitch) * .16 };
      element.style.transform = pose(current.pitch, current.yaw);
      frame = Math.abs(target.yaw - current.yaw) + Math.abs(target.pitch - current.pitch) > .05 ? requestAnimationFrame(step) : 0;
    };
    const look = (event: PointerEvent) => {
      const box = element.getBoundingClientRect();
      const dx = event.clientX - (box.left + box.width / 2);
      const dy = event.clientY - (box.top + box.height / 2);
      // Far-away cursors turn the head fully; nearby ones only a little, like an in-game player.
      target = { yaw: 58 * Math.tanh(dx / 240), pitch: -42 * Math.tanh(dy / 240) };
      if (!frame) frame = requestAnimationFrame(step);
    };
    element.style.transform = pose(current.pitch, current.yaw);
    window.addEventListener("pointermove", look);
    return () => { window.removeEventListener("pointermove", look); cancelAnimationFrame(frame); };
  }, [depth]);

  const pixel = edge / 8;
  const texture: CSSProperties = { backgroundImage: `url(${url})`, backgroundSize: `${64 * pixel}px auto` };
  return <span className={`player-head ${className}`} style={{ width: size, height: size, perspective: edge * 5 }} aria-hidden="true">
    <span ref={cube} className="player-head-cube" style={{ width: edge, height: edge }}>
      {[0, 32].map(u => <span key={u} className={u ? "player-head-hat" : "player-head-base"}>
        {headFaces(u, edge / 2).map(face => <span key={face.name} className={`player-head-face ${face.name}`} style={{ ...texture, width: edge, height: edge, backgroundPosition: `${-face.x * pixel}px ${-face.y * pixel}px`, transform: face.transform }} />)}
      </span>)}
    </span>
  </span>;
}
