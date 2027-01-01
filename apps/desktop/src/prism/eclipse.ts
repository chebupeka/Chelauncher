import { artImage } from "./art";
import { type Pen, clamp, ease, glint, tau } from "./cel";
import { resolution, type Lens } from "./lens";
import { type Theme } from "./theme";
import { type Frame } from "./landing";

export const foregroundEnd=.86;
export const totality=foregroundEnd*.5;
const focus=2.16;
const z=2.246;

export function eclipse(p:Pen, w:number,h:number,exit:number, theme:Theme, frame:Frame, lens?:Lens|null, star?:{x:number;y:number}) {
  const phase=clamp(exit/foregroundEnd);
  if (phase<=0 || phase>=1) return;
  const span=Math.hypot(w,h)*.5;
  const dx=w*.5,dy=h*.5;
  const d=phase*2-1;
  const azimuth=-2.28-.37*d;
  const ca=Math.cos(azimuth),sa=Math.sin(azimuth);
  const a=d*(2.26+.39*d*d);
  const cx=a*ca,cy=a*sa;
  const lock=1-ease((phase-.36)/.133);
  const sunX=((star?.x ?? dx)-dx)*lock/span;
  const sunY=(((star?.y ?? h*.441)-h*.441)*lock-h*.059)/span;
  const image=lens?.render(theme,"planet",phase,resolution(p),focus,{
    dx:dx/span,dy:dy/span,transit:[ca,sa,a,z],sunlight:[sunX,sunY,(frame.x-dx)/span,(frame.y-dy)/span],
  });
  p.save();
  if (image) p.drawImage(image,0,0,w,h);
  else {
    // The projected silhouette is a conic even on the software path.
    const delta=z*z-1;
    const rx=focus*Math.sqrt(delta+a*a)/delta;
    const ry=focus/Math.sqrt(delta);
    p.save();
    p.translate(dx,dy);
    p.scale(span,span);
    p.rotate(azimuth);
    p.translate(focus*a*z/delta,0);
    p.beginPath();
    p.ellipse(0,0,rx,ry,0,0,tau);
    p.clip();
    p.fillStyle="#110a22";
    p.fillRect(-rx,-ry,2*rx,2*ry);
    const paint=artImage("tempest");
    if (paint) {
      p.globalAlpha=theme==="A" ? .185 : .36;
      p.save();
      p.scale(rx,ry);
      p.rotate(-azimuth-.42+.37*phase);
      p.drawImage(paint,-1,-1,2,2);
      p.restore();
      p.globalAlpha=1;
    }
    const cold=ease((phase-.32)/.43);
    const rim=p.createRadialGradient(0,0,.54,0,0,1);
    rim.addColorStop(0,"#0000");
    const heat=theme==="A" ? [65,245,199] : [255,123,55];
    const sky=theme==="B" ? [241,26,133] : [83,95,255];
    const tint=heat.map((v,i)=>Math.round(v+(sky[i]-v)*cold)).join(",");
    rim.addColorStop(.65,"rgba("+tint+",.16)");
    rim.addColorStop(.91,"rgba("+tint+",.44)");
    rim.addColorStop(.988,"rgba("+tint+",.93)");
    rim.addColorStop(1,"#fff2e1");
    p.scale(rx,ry);
    p.fillStyle=rim;
    p.fillRect(-1,-1,2,2);
    p.restore();
  }
  if (star && phase<.47) {
    const along=(cx*sunX+cy*sunY+z*focus)/Math.hypot(sunX,sunY,focus);
    const miss=Math.sqrt(Math.max(0,a*a+z*z-along*along));
    const contact=ease((miss-.964)/.055)*(1-ease((miss-1.026)/.219));
    if (contact>0) glint(p,star.x,star.y,span*.054*contact, "#ffdeaa");
  }
  p.restore();
}
