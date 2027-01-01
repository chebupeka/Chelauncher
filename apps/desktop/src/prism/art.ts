import type { Pen } from "./cel";
import horizon from "../assets/prism/horizon.png";
import vortex from "../assets/prism/vortex.png";
import daybreak from "../assets/prism/daybreak.png";
import wisps from "../assets/prism/wisps.png";
import moons from "../assets/prism/moons.png";
import orbit from "../assets/prism/orbit.png";
import quasar from "../assets/prism/quasar.png";
import ember from "../assets/prism/ember.png";
import quasarOrbit from "../assets/prism/quasar-orbit.png";
import emberOrbit from "../assets/prism/ember-orbit.png";
import quasarVortex from "../assets/prism/quasar-vortex.png";
import emberVortex from "../assets/prism/ember-vortex.png";
import quasarDawn from "../assets/prism/quasar-dawn.png";
import emberDawn from "../assets/prism/ember-dawn.png";
import satellites from "../assets/prism/satellites.png";
import currents from "../assets/prism/currents.png";
import tempest from "../assets/prism/tempest.png";
import radiance from "../assets/prism/radiance.png";
import { themes, themeIds, defaultTheme, type Theme } from "./theme";

const urls = { horizon, vortex, daybreak, wisps, moons, orbit, quasar, ember, quasarOrbit, emberOrbit,
  quasarVortex, emberVortex, quasarDawn, emberDawn, satellites, currents, radiance, tempest };
export const preview = (id: Theme) => urls[themes[id].sky];
export function bodyArt(id: Theme): Plate[] {
  return id==="C" ? ["wisps","moons"] : ["currents","satellites"];
}
export function flightArt(id: Theme): Plate[] {
  const { sky, stamp, tunnel, dawn } = themes[id];
  return [sky,stamp,tunnel,dawn,"radiance","tempest",...bodyArt(id)];
}
type Plate = keyof typeof urls;
export const allArt = Object.keys(urls) as Plate[];
const images = new Map<Plate, HTMLImageElement>();
const requests = new Map<Plate, Promise<void>>();

// Use the original illustration right up to the edge of the game window.
// Feather just its outer margins, so the part behind the game controls
// merges into black. The game exporter uses the very same painted layer.
let landing: { theme:Theme; image:HTMLCanvasElement } | undefined;
export function landingPlate(theme: Theme) {
  if (landing?.theme===theme) return landing.image;
  const source=images.get(themes[theme].sky);
  if (!source) return null;
  const image=document.createElement("canvas");
  const w=image.width=source.naturalWidth;
  const h=image.height=source.naturalHeight;
  const p=image.getContext("2d");
  if (!p) return null;
  p.drawImage(source,0,0);
  p.globalCompositeOperation="destination-in";
  for (const vertical of [false,true]) {
    const ramp=p.createLinearGradient(0,0,vertical?0:w,vertical?h:0);
    const stops=vertical
      ? [[0,0],[.09,.47],[.195,1],[.72,1],[.9,.45],[1,0]]
      : [[0,0],[.08,.045],[.185,.49],[.325,1],[.825,1],[1,0]];
    for (const [at,alpha] of stops) ramp.addColorStop(at,`rgba(0,0,0,${alpha})`);
    p.fillStyle=ramp;
    p.fillRect(0,0,w,h);
  }
  landing={theme,image};
  return image;
}

// The picker can switch back instantly. Only the chosen sky needs its flight
// and planet sheets. Drop stale requests too, even if a decode is in progress.
export function retainFlight(theme: Theme) {
  const keep = new Set(flightArt(theme));
  for (const id of themeIds) keep.add(themes[id].sky);
  for (const key of requests.keys()) {
    if (keep.has(key)) continue;
    requests.delete(key);
    images.delete(key);
  }
}

// Share pending decodes. A missing illustration must never hold up a launch.
export function loadArt(keys: Plate[] = allArt) {
  return Promise.all(keys.map(key => {
    let ready = requests.get(key);
    if (!ready) {
      const image = new Image();
      image.decoding = "async";
      image.src = urls[key];
      ready = image.decode().then(() => {
        if (requests.get(key) === ready) images.set(key, image);
      }).catch(() => {
        if (requests.get(key) !== ready) return;
        requests.delete(key);
        console.warn("Could not decode the illustration", key);
      });
      requests.set(key, ready);
    }
    return ready;
  }));
}

export const hasArt = (key: Plate) => images.has(key);
export const artImage = (key: Plate) => images.get(key);

// Use a stable sampling surface. Canvas 2D can change its filter when
// switching between a decoded image and a canvas during a turn.
const surfaces = new WeakMap<HTMLImageElement, HTMLCanvasElement>();
export function flightPlate(key: Plate) {
  const img = images.get(key);
  if (!img) return null;
  let canvas=surfaces.get(img);
  if (!canvas) {
    canvas=document.createElement("canvas");
    canvas.width=img.naturalWidth;
    canvas.height=img.naturalHeight;
    const pen=canvas.getContext("2d");
    if (!pen) return null;
    pen.drawImage(img,0,0);
    surfaces.set(img,canvas);
  }
  return canvas;
}

// Coordinates are the optical centres in the paintings, not the image midpoints.
export const centres = {
  horizon: [835,391], vortex: [834,467], daybreak: [836,460], orbit: [842,518],
  quasar: [835,425], ember: [836,395], quasarOrbit: [826,544], emberOrbit: [827,512],
  quasarVortex: [835,462], emberVortex: [835,468], quasarDawn: [837,464], emberDawn: [837,463],
};
export function painting(p: Pen, key: keyof typeof centres, width: number, projected?: HTMLCanvasElement | null) {
  const img = images.get(key);
  if (!img) return;
  const [x,y] = centres[key];
  const scale = width / img.naturalWidth;
  p.drawImage(projected ?? img, -x*scale, -y*scale, width, img.naturalHeight*scale);
}

export function wisp(p: Pen, index: number, width: number, theme: Theme=defaultTheme) {
  const img = images.get(theme==="C" ? "wisps" : "currents");
  const row = theme==="A" ? 0 : theme==="B" ? 1 : Math.floor(index/2);
  if (img) p.drawImage(img, (index%2)*768, row*512, 768,512, -width/2,-width/3,width,width*2/3);
}

// The atlas is a painting. The gutters are at x=657 and y=633, slightly
// off centre. Align on the body, including in shots where its rings pass by.
const worlds = [
  [0,0,657,633,322,337,231],
  [657,0,597,633,931,321,249],
  [0,633,657,621,317,961,207],
  [657,633,597,621,943,950,248],
];
// On the second sheet the ring in the last cell crosses the centre line.
const planets = [
  [0,0,640,627,312,326,251],
  [640,0,614,627,922,327,254],
  [0,627,589,627,311,933,253],
  [589,627,665,627,915,931,254],
];
export function moon(p: Pen, index: number, radius: number, theme: Theme=defaultTheme) {
  const img = images.get(theme==="C" ? "moons" : "satellites");
  if (!img) return;
  const atlas = theme==="C" ? worlds : planets;
  const [x,y,w,h,cx,cy,r] = atlas[index%atlas.length];
  const k = radius/r;
  p.drawImage(img,x,y,w,h,(x-cx)*k,(y-cy)*k,w*k,h*k);
}
