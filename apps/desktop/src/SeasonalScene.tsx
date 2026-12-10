import { useEffect, useRef } from "react";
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
  try { return localStorage.getItem("chelauncher.atmosphere") !== "off"; }
  catch { return true; }
}

export function SeasonalScene({ season, enabled }: { season: Season; enabled: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    if (!canvas.current || !enabled || season === "summer") return;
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
    };
  }, [enabled, season]);

  return <canvas ref={canvas} className="seasonal-scene" aria-hidden="true" data-season={season} hidden={!enabled || season === "summer"} />;
}
