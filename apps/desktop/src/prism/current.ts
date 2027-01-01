import { type Pen, ease, glint } from "./cel";
import { flightPlate, moon, painting } from "./art";
import { themes, type Theme } from "./theme";
import { resolution, type Lens } from "./lens";

// Seconds to the camera plane, lateral offset, radius at one second, atlas cell.
// Draw the farthest planet first. Its lit hemisphere faces the destination.
const worlds = [
  [20.85,-747,160,326,1],
  [16.4,641,-228,248,2],
  [11.55,-783,-202,335,0],
];

function nearField(p: Pen, time: number, cycle: number, theme: Theme) {
  for (const [pass,px,py,size,cell] of worlds) {
    const z=pass-time;
    if (z>9.5 || z<=.06) continue;
    const dx=px/z, dy=py/z, r=size/z;
    if (Math.abs(dx)>1760+1.55*r || Math.abs(dy)>1170+1.55*r) continue;
    p.save();
    p.globalAlpha*=ease((9.5-z)/3.2);
    if (p.globalAlpha===0) { p.restore(); continue; }
    p.translate(dx,dy);
    if (dx>0) p.scale(-1,1);
    const variant=(cell+cycle)%4;
    p.rotate(.024*(time-pass+4) - (variant===1 ? .17 : 0));
    // Filter the distant rings without switching to an expensive cubic
    // filter as a planet grows past its native resolution.
    p.imageSmoothingQuality="medium";
    moon(p,variant,r,theme);
    if (cell===0) {
      p.translate(r*(1.55+.28*Math.sin(time*.58)),r*(-1.05+.47*Math.cos(time*.58)));
      p.rotate(-.27);
      moon(p,(variant+3)%4,r*.135,theme);
    }
    p.restore();
  }
}

export function throughSpace(
  p: Pen, time: number, cycle: number, span: number, theme: Theme, lens?: Lens | null,
) {
  p.save();
  if (cycle%2) p.scale(-1,1);
  // Light runs inside the painted ribbons. Keep the sky between them clear.
  const sky=lens?.render(theme,"dawn",time,resolution(p));
  const width=span*(1.01+.013*(time-4));
  painting(p,themes[theme].dawn,width,sky ?? flightPlate(themes[theme].dawn));
  glint(p,0,0,(10+Math.sin(time*1.7)*3),themes[theme].star);
  nearField(p,time,cycle,theme);
  p.restore();
}
