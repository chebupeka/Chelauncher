import { centres } from "./art";
import { diskData } from "./orbitData";
import { samplePath } from "./disk";
import { type Pen, paper, spectrum, ease, glint } from "./cel";
import { themes, type Theme } from "./theme";

// Trace the near edge in the drawing's own coordinate system. The same
// spine drives the current, moving highlights and foreground mesh.
const ribbons = {
  A: [[0,94],[85,161],[191,222],[330,283],[480,336],[562,362],[663,397],
      [752,428],[805,449],[863,460],[902,463],[967,462],[1031,468],[1672,630]],
  B: [[0,705],[118,627],[240,565],[331,491],[394,466],[484,454],[571,454],
      [652,461],[748,470],[820,470],[909,461],[1014,432],[1130,388],[1267,326],
      [1353,288],[1460,255],[1558,238],[1630,233],[1672,234]],
  C: [[0,140],[32,170],[80,204],[140,246],[196,274],[248,303],[315,334],[375,357],
      [465,387],[519,401],[572,421],[610,435],[645,444],[688,458],[720,467],
      [750,474],[789,480],[821,483],[872,483],[910,479],[941,475],[982,468],
      [1012,464],[1085,461],[1140,469],[1214,488],[1312,528],[1396,564],[1454,567],[1509,544],[1616,481],[1672,451]],
};

export function band(theme: Theme, x: number) {
  const knots = ribbons[theme];
  let i = 1;
  while (i < knots.length-1 && knots[i][0] < x) i++;
  const [x0,y0] = knots[i-1], [x1,y1] = knots[i];
  const [xa,ya] = knots[Math.max(0,i-2)], [xb,yb] = knots[Math.min(knots.length-1,i+1)];
  const u = (x-x0)/(x1-x0);
  // Cubic Hermite with tangents at each knot. No corners in a moving trace.
  return y0 + (y1-y0)*ease(u) + (x1-x0)*u*(1-u)*((1-u)*(y1-ya)/(x1-xa)-u*(yb-y0)/(xb-x0));
}

export const beacons = {
  A: [[944,154,3.8],[1195,221,4.2],[1326,121,3.6],[1015,133,2.4]],
  B: [[293,145,21],[440,232,8],[1513,376,17],[1219,592,8]],
  C: [[302,229,15],[1474,86,20],[1078,596,13]],
};

// Software fallback. A tapered strip modulates the existing ink along
// each orbit. Overlay leaves deep black unchanged and introduces no motes.
export function orbitLight(p: Pen, t: number, hover: number, theme: Theme, stamp=false) {
  const scale=stamp ? theme==="A" ? 50 : 159 : themes[theme].radius;
  const { tracks }=diskData(theme);
  const a=new Float32Array(3), b=new Float32Array(3);
  const alpha=p.globalAlpha;
  p.save();
  p.globalCompositeOperation="overlay";
  const lanes=Math.floor(tracks.length/2);
  for (let i=0;i<5;i++) {
    const row=2*Math.floor(lanes*(i+.33)/5);
    const { track,rate }=tracks[row];
    const start=i*.383-t*rate;
    const length=.28+.032*i;
    p.beginPath();
    for(let n=0;n<=96;n++) {
      const u=n<=48 ? n/48 : 2-n/48;
      const at=start+u*length;
      samplePath(track,at,a);
      samplePath(track,at+.001,b);
      const dx=b[0]-a[0], dy=b[1]-a[1];
      const width=(n<=48 ? .075 : -.075)*Math.sin(Math.PI*u)/Math.max(.0001,Math.hypot(dx,dy));
      p.lineTo((a[0]+width*dy)*scale,(a[1]-width*dx)*scale);
    }
    p.closePath();
    p.globalAlpha=alpha*(.46+.15*hover);
    p.fillStyle=i%2 ? themes[theme].star : paper;
    p.fill();
  }
  p.restore();
}

export function lights(p: Pen, theme: Theme, t: number, hover: number, live: boolean) {
  const [cx,cy] = centres[themes[theme].sky];
  const alpha=p.globalAlpha;
  p.save();
  p.translate(-cx,-cy);
  if (!live || theme==="A") for (const [x,y,size] of beacons[theme]) {
    const brightness = (1+Math.cos(t*2.1+x))*.5;
    p.globalAlpha = alpha*(.16+.64*brightness);
    glint(p,x,y,size*(.85+.61*brightness),paper);
  }

  const first = theme==="B" ? 330 : 90;
  const last = theme==="A" ? 935 : theme==="B" ? 1660 : 1400;
  const head = ((t*.141+.415)%1)*(last-first+460) + first;
  const fade = ease((head-first)/180)*ease((last-head)/116);
  if (fade>0) {
    const y = (x: number) => band(theme,x);
    for (let j=0;j<7;j++) {
      p.globalAlpha = alpha*fade*(.42+.35*hover);
      p.fillStyle=spectrum[j];
      p.beginPath();
      for (let n=0;n<=40;n++) {
        const u=(n<=20?n:40-n)/20;
        const x=head-(131+8*j)*u;
        p.lineTo(x,y(x)+(j+(n>20?-2.8:-4))*Math.sin(Math.PI*u)*1.71);
      }
      p.fill();
    }
    p.globalAlpha=alpha*fade;
    glint(p,head,y(head),8+8*hover,paper);
  }
  p.restore();
}
