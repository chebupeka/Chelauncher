import {
  type Pen, black, paper, spectrum, ease, glint, starField,
} from "./cel";
import { painting, flightPlate } from "./art";
import { themes, defaultTheme, type Theme } from "./theme";
import { lights, orbitLight } from "./orbits";
import { resolution, type Lens } from "./lens";
import { journey } from "./vortex";
import { dive, enterSeconds, releaseStar } from "./fall";
import { fallPlate } from "./software";
import { approachSeconds } from "./flightClock";
import { arrivalPose, bearing, destination, menuBackdrop, homePlate, softMargin, type Landing } from "./landing";
export { destination, menuLayer, menuSky, type Landing } from "./landing";

export { black, spectrum, starField, approachSeconds };
export { loadArt, hasArt, allArt } from "./art";
export { enterSeconds };
import { eclipse, foregroundEnd, totality } from "./eclipse";
export { foregroundEnd };

export type Flight = {
  // Camera seconds since Play, independent of how often the backend emits progress.
  travel: number | null;
  playY?: number; // Button centre as a fraction of the canvas height.
  theme?: Theme;
  lens?: Lens | null;
  exit?: number;
  rejoin?: number;
  dx?: number;
  dy?: number;
  hover?: number;
  aside?: number;
  landing?: Landing;
  sceneTime?: number;
};

export function drawStamp(p: Pen, elapsed=0, theme: Theme=defaultTheme, lens?: Lens | null) {
  const {width:w, height:h} = p.canvas;
  p.clearRect(0,0,w,h);
  p.save();
  p.translate(w/2,h*.55);
  const live=lens?.render(theme,"stamp",elapsed,w);
  painting(p,themes[theme].stamp,w,live);
  if (!live) {
    p.save();
    p.scale(w/1672,w/1672);
    orbitLight(p,elapsed,0,theme,true);
    p.restore();
  }
  glint(p, -325,-175, 12+Math.sin(elapsed*2.7)*3,paper);
  glint(p, 286,153, 8+Math.cos(elapsed*2.2)*2,"#cebbff");
  glint(p, 414,-79, 11+Math.cos(elapsed*2.9)*4,"#9dfff9");
  glint(p, -386,129, 10+Math.sin(elapsed*1.9)*4,"#ff83ae");
  p.restore();
}

function clearEdge(p: Pen, w: number, h: number, alpha: number, travel = 0) {
  p.save();
  const fade = ease((travel-.36)/.66);
  const shade = p.createLinearGradient(0,0,0,h);
  shade.addColorStop(0,`rgba(0,0,0,${alpha*(1-fade*.24)})`);
  shade.addColorStop(.095,`rgba(0,0,0,${alpha*.4})`);
  shade.addColorStop(.176,"#0000");
  shade.addColorStop(.68-.03*fade,"#0000");
  shade.addColorStop(.84-.014*fade,`rgba(0,0,0,${alpha*(.43+.4*fade)})`);
  shade.addColorStop(1,`rgba(0,0,0,${alpha*(.81+.16*fade)})`);
  p.fillStyle=shade;
  p.fillRect(0,0,w,h);
  p.restore();
}

function home(p: Pen, w: number, h: number, s: number, t: number, flight: Flight, span: number) {
  const {travel,dx=0,dy=0,hover=0,aside=0,theme=defaultTheme}=flight;
  const { sky, radius: core } = themes[theme];
  const age=travel ?? 0;
  const sway=1-ease(age/.66);
  const x = .5*w + w*.248*aside*sway + dx*.38*sway;
  const y = h*(.418+.023*ease((age-1.91)/.68)+.043*aside*sway) + dy*.38*sway;
  const base = Math.max(w*1.03,h*1.84)*(1+.013*hover*sway);
  const back=travel===null ? flight.rejoin ?? 1 : 1;
  const landing=flight.landing ?? "menu";
  const u=ease(back);
  const border=ease((back-.21)/.76);
  const front={x,y,width:base,angle:0};
  const frame=back<1 ? bearing(w,h,arrivalPose(w,h,landing,theme),front,u) : front;
  const k=frame.width/1672;
  const move=age>.24 ? dive(age,theme) : undefined;
  let guide={x,y};
  if (move && move.open>0) {
    p.save();
    p.translate(x,y);
    p.scale(s,s);
    const axis=journey(p,age,span,theme,flight.lens,move.radius*k/s);
    guide={x:x+axis.x*s,y:y+axis.y*s};
    p.restore();
  }
  const seconds=t+.18*age*age;
  function draw() {
    p.save();
    p.translate(frame.x,frame.y);
    p.rotate(frame.angle);
    p.scale(k,k);
    const fall=move && [move.radius,move.tilt,move.open,move.bank];
    const live=flight.lens?.render(theme,"sky",seconds,resolution(p),hover*.51+ease(age),{dx:dx*sway,dy:dy*sway,fall,bearing:u});
    // Keep the software sampling surface through the end of the return.
    // Switching to a decoded image here shifts fine lines by a fraction of a pixel.
    const source=live ?? flightPlate(sky);
    if (!live && move && source) {
      const mix=ease((age-.24)/.18);
      if(mix<1) painting(p,sky,1672,source);
      p.globalAlpha*=mix;
      fallPlate(p,theme,move,source);
    }
    else if (!live && back<1 && source) homePlate(p,theme,u,source);
    else painting(p,sky,1672,source);
    p.globalAlpha=border*(1-ease((age-.24)/.28));
    if (p.globalAlpha>0) lights(p,theme,seconds,hover,!!live);
    p.globalAlpha=(landing==="panorama" ? border : 1)*(1-ease((age-.31)/.36));
    if (!live && p.globalAlpha>0) orbitLight(p,seconds,hover,theme);
    p.restore();
  }
  if (u<1) destination(p,w,h,t,landing,theme,flight.lens,{u,draw});
  else draw();

  // Flecks at different distances react to the pointer while the camera rests.
  p.save();
  p.translate(w*.5,h*.5);
  p.globalAlpha=.73*sway*border;
  if (sway>0) starField(p,w,h,s*.77,t,dx,dy,[frame.x-w*.5,frame.y-h*.5,(core+2)*k]);
  p.globalAlpha=1;
  p.restore();

  if (aside>0) {
    p.save();
    p.globalAlpha = aside;
    const edge = p.createLinearGradient(0,0,w*.58,0);
    edge.addColorStop(0,black); edge.addColorStop(.46,black); edge.addColorStop(1,"#03030300");
    p.fillStyle=edge;
    p.fillRect(0,0,w*.58,h);
    p.restore();
  }

  if (travel===null) {
    clearEdge(p,w,h,border);
    return;
  }
  return releaseStar(p,age,w,h,x,y,flight.playY ?? .85) ?? guide;
}

/** One continuous shot from the launcher to the in-game title screen. */
export function drawSky(p: Pen,w: number,h: number,t: number,flight: Flight) {
  const { travel,exit=0,landing="menu",theme=defaultTheme }=flight;
  const s=Math.min(w/1150,h/744);
  const span = Math.max(1.13*w,2.035*h+.18*w)/s + 86;
  p.save();
  p.fillStyle=black;
  p.fillRect(0,0,w,h);
  const revealTime=flight.sceneTime ?? t;
  let star;
  if (exit>=totality) {
    destination(p,w,h,revealTime,landing,theme,flight.lens);
  } else if (travel===null || travel<enterSeconds) {
    star=home(p,w,h,s,t,flight,span);
  } else {
    p.save();
    p.translate(w*.5,h*.441);
    p.scale(s,s);
    const axis=journey(p,travel,span,theme,flight.lens);
    if(exit>0) star={x:w*.5+axis.x*s,y:h*.441+axis.y*s};
    p.restore();
  }
  if (exit>0 && exit<foregroundEnd) eclipse(p,w,h,exit,theme,arrivalPose(w,h,landing,theme),flight.lens,star);
  if (travel!==null) {
    // At totality the edge lighting belongs to the foreground planet,
    // including when the game was ready during the first second.
    clearEdge(p,w,h,1-ease((exit-.18)/.55),Math.max(travel,exit*3));
  }
  p.restore();
}

// Upload the next sky and prepare the glass and silhouette clips before
// play, without forcing a CPU readback from the GPU.
const prepared = new Set<Theme>();
export async function prepareFlight(theme: Theme=defaultTheme) {
  menuBackdrop(theme);
  softMargin(theme);
  if (prepared.has(theme) || typeof createImageBitmap !== "function") return;
  prepared.add(theme);
  const c = document.createElement("canvas");
  c.width=960;
  c.height=600;
  const p = c.getContext("2d", { alpha: false });
  if (!p) return;
  // Sample the dive while the cloud wall and the tunnel overlap.
  const shots = [[1.63,0],[5.6,0],[10,.24],[10,.58]];
  try {
    for (const [i,[travel, exit]] of shots.entries()) {
      p.save();
      p.translate(i%2*480, i>1 ? 300 : 0);
      p.beginPath();
      p.rect(0,0,480,300);
      p.clip();
      drawSky(p,480,300,travel,{travel, exit, landing:"intro",theme});
      p.restore();
    }
    (await createImageBitmap(c)).close();
  }
  catch { /* a discarded device can still draw the regular frames */ }
  finally { c.width = c.height = 1; }
}
