import { ease, glint, mix, paper, type Pen } from "./cel.ts";
import { MotionClock } from "./flightClock.ts";

// The head of a measured trail is a file count. Starlight can travel along
// completed work even when that count stands still. Unknown work has no head.
export class TraceClock {
  seconds = 0;
  known = 0;
  value = 0;
  private stage = "";
  private previous: number | null = null;
  private readonly motion = new MotionClock();

  update(now: number, stage: string, value: number | null, reduced: boolean) {
    const dt = this.motion.step(this.previous===null ? 0 : now-this.previous,true);
    const initial = this.previous === null || reduced;
    this.previous = now;
    if (!reduced) this.seconds += dt;

    if (value !== null) {
      // Only a new task may start at zero. Never pull the light back across
      // the previous task when its total is replaced by another file list.
      if (initial || stage!==this.stage || value<this.value-.01 || this.known<.001) {
        this.value = value;
        if (!initial) this.known = 0;
      } else {
        this.value = mix(this.value,value,1-Math.exp(-dt*12));
        if (Math.abs(value-this.value)<.00025) this.value=value;
      }
    }
    const target = Number(value!==null);
    this.known = initial ? target : mix(this.known,target,1-Math.exp(-dt*10));
    this.stage = stage;
  }
}

// The tail has gone transparent before the next star enters at the left.
// Two unequally spaced filaments share the same direction of travel.
export function trailPhase(seconds: number, index: number) {
  const phase = seconds*.474 + .211 + index*.49;
  return (phase-Math.floor(phase))*1.56-.025;
}

const colours = ["#fc567e","#ff9963","#ffe786","#6df4cd","#6bcfff","#8781ff","#eca4ff"];

function wake(p: Pen, x: number, length: number, strength: number, time: number) {
  if (strength<.001) return;
  p.save();
  p.translate(x,0);
  p.globalAlpha=strength;
  const ribbon=p.createLinearGradient(-length,0,0,0);
  ribbon.addColorStop(0,"#785cff00");
  ribbon.addColorStop(.24,"#775cff99");
  ribbon.addColorStop(.52,"#57cbff");
  ribbon.addColorStop(.685,"#fff2a1");
  ribbon.addColorStop(.81,"#fdb5fe");
  ribbon.addColorStop(1,paper);
  p.fillStyle=ribbon;
  // A second reflection stays inside the same stroke.
  const wave = .48 + .15*Math.sin(time*4);
  p.fillRect(-length*wave,-.5,length*wave,1);
  p.beginPath();
  p.moveTo(-length,0);
  p.bezierCurveTo(-length*.48,-.4,-length*.24,-2,0,-1.7);
  p.lineTo(0,1.7);
  p.bezierCurveTo(-length*.24,2,-length*.48,.4,-length,0);
  p.fill();

  p.restore();
}

export function paintTrace(p: Pen, w: number, h: number, clock: TraceClock, reduced: boolean) {
  const t=reduced ? .31 : clock.seconds, level=clock.known;
  p.clearRect(0,0,w,h);
  p.save();
  p.translate(14,h*.5);
  const width = w-28;
  // A quiet tapered rail, then a fixed colour at each distance along it.
  const rail=p.createLinearGradient(0,0,width,0);
  rail.addColorStop(0,"#b6adff00");
  rail.addColorStop(.13,"#c6c5f25c");
  rail.addColorStop(.87,"#c6c5f25c");
  rail.addColorStop(1,"#b6adff00");
  p.fillStyle=rail;
  p.fillRect(0,-1,width,2);
  if (level>.001) {
    const x=clock.value*width;
    const ink=p.createLinearGradient(0,0,width,0);
    colours.forEach((c,i)=>ink.addColorStop(i/(colours.length-1),c));
    p.globalAlpha=level;
    p.fillStyle=ink;
    p.fillRect(0,-1.5,x,3);
    p.save();
    p.beginPath();
    p.rect(0,-12,x,24);
    p.clip();
    wake(p,x,Math.min(x,90),.74*level,t);
    if (!reduced) wake(p,trailPhase(t,0)*width,width*.29,.67*level,t*.86);
    p.restore();
    glint(p,x,0,7.35+.63*Math.sin(t*5.7),paper);
  }
  if (level<.999) {
    for(let i=0;i<2;i++) {
      const u=trailPhase(t,i);
      const alpha=(1-level)*(i===0?1:.88);
      const fade=ease(u/.087)*ease((1-u)/.09);
      p.save();
      p.beginPath();
      p.rect(0,-14,width,28);
      p.clip();
      wake(p,u*width,width*(i===0?.44:.37),alpha*ease((1.37-u)/.43),t+i);
      p.restore();
      p.globalAlpha=fade*alpha;
      glint(p,u*width,0,(i===0?8:6.25)+.63*Math.sin(5.7*t),i===0?paper:"#8fe1ff");
    }
  }
  p.restore();
}
