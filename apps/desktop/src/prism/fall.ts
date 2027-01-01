import { type Pen, clamp, ease, glint, mix, spectrum } from "./cel";
import { themes, type Theme } from "./theme";

// The eye crosses the near rim before the incoming glass can be seen.
export const enterSeconds=2.64;
export type Dive={ radius:number; open:number; bank:number; tilt:number };

export function dive(age:number,theme:Theme):Dive {
  const d=clamp((age-.24)/2.28);
  const tilt=ease((age-.29)/.87);
  const bank=.73*ease((age-.38)/1.92);
  const open=ease((age-.69)/.52);
  const radius=themes[theme].radius+1455*d*d*(.215+.785*d);
  return { radius,open,bank,tilt };
}

// A single light is released from the centre of Play. Its path becomes
// radial at the horizon, with the last few colours falling behind it.
export function releaseStar(p:Pen, age:number, w:number, h:number, x:number,y:number, playY:number) {
  if(age<=0 || age>1.65) return;
  const unit=Math.min(w/1150,h/744);
  const duration=.812;
  function point(sec:number, lane:number) {
    const t=clamp(sec/duration), k=1-t, v=t*k;
    const spread=unit*(1.9+1.67*t)*Math.sin(Math.PI*t)*lane;
    return [
      mix(w*.5,x,t)+3*v*(92*k-96*t)*unit+spread,
      mix(h*playY,y,1-k**1.18)+spread*(.77-t)*.77,
    ];
  }
  p.save();
  p.globalAlpha*=1-ease((age-.79)/.34);
  for (let j=0;j<7;j++) {
    p.fillStyle=spectrum[j];
    p.beginPath();
    for(let i=0;i<=36;i++){
      const progress=i<=18 ? i/18 : 2-i/18;
      const t=age-.336*progress;
      const [px,py]=point(t,(j+(i>18?1.26:0)-3.5)*(1-progress*progress));
      p.lineTo(px,py);
    }
    p.fill();
  }
  p.restore();
  const [sx,sy]=point(age,0);
  const size=unit*(14+11*ease((age-.48)/.285))*ease(age/.14)*(1-.84*ease((age-.81)/.36))*(1-ease((age-1.35)/.27));
  if (size>.01) glint(p,sx,sy,size,"#fff9de");
  return {x:sx,y:sy};
}
