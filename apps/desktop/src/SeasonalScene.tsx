import { useEffect, useRef, useSyncExternalStore } from "react";
import leafAtlas from "./assets/seasons/autumn-leaves.png";
import petalAtlas from "./assets/seasons/spring-petals.png";
import { startAtmosphere } from "./atmosphere";

export type Season = "autumn" | "winter" | "spring" | "summer";

export function currentSeason(date = new Date()): Season {
  const month = date.getMonth();
  if (month >= 8 && month <= 10) return "autumn";
  if (month === 11 || month <= 1) return "winter";
  return month <= 4 ? "spring" : "summer";
}

export const seasonNames: Record<Season, string> = {
  autumn: "Осенняя атмосфера", winter: "Зимняя атмосфера", spring: "Весенняя атмосфера", summer: "Летняя атмосфера",
};

export function readAtmospherePreference() {
  try { return localStorage.getItem("chelauncher.atmosphere") === "on"; }
  catch { return false; }
}

function listenForVisibility(update: () => void) {
  document.addEventListener("visibilitychange", update);
  return () => document.removeEventListener("visibilitychange", update);
}

export function SeasonalScene({ season, enabled, releaseWhileHidden = false }: {
  season: Season;
  enabled: boolean;
  releaseWhileHidden?: boolean;
}) {
  const hidden = useSyncExternalStore(listenForVisibility, () => document.hidden);
  const active = enabled && season !== "summer" && !(releaseWhileHidden && hidden);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    if (!canvas.current || !active) return;
    const surface = canvas.current;
    const atlas = season === "spring" ? petalAtlas : leafAtlas;
    let stop = startAtmosphere(surface, atlas, season);
    const restore = () => {
      stop();
      stop = startAtmosphere(surface, atlas, season);
    };
    surface.addEventListener("webglcontextrestored", restore);
    return () => {
      surface.removeEventListener("webglcontextrestored", restore);
      stop();
      // Release the backing store as well as textures and shader resources.
      if (document.hidden) { surface.width = 1; surface.height = 1; }
    };
  }, [active, season]);

  return <canvas ref={canvas} className="seasonal-scene" aria-hidden="true" data-season={season} hidden={!active} />;
}
