import { circularOrbit, frequency, shadow, stable } from "./schwarzschild.ts";
import { type Theme } from "./theme.ts";

// Left of the black hole the flow approaches the viewer. The near stream
// crosses the shadow towards the right. Inclination is independent of the
// roll of the illustration. Radii, impact distances and time are in M.
const view = {
  A: { cosine:.273, roll:.308, clock:27 },
  B: { cosine:.397, roll:-.136, clock:16.5 },
  C: { cosine:.472, roll:-.018, clock:15.8 },
};
const tau = 2*Math.PI;
const resolution = 192;

// Separate radial swaths let the dye stretch under differential rotation.
// A second, much more compressed image arrives on the opposite side.
const belts = [stable,7.4,9.3,12.2,16.3,22,30];
const rails = 5;
const count = belts.length-1;
export const floats = 10;

export function diskClock(theme: Theme) { return view[theme].clock; }

export function diskMesh(theme: Theme) {
  const { cosine,roll } = view[theme];
  const cos=Math.cos(roll), sin=Math.sin(roll);
  const pts = new Float32Array(count*2*rails*(resolution+1)*floats);
  const faces = new Uint16Array(count*2*(rails-1)*resolution*6);
  let p=0, f=0;
  // Painter's order. Rays returning around the shadow are underneath
  // the primary image and the near side can occlude them.
  for (const echo of [true,false]) {
    for (let lane=count-1; lane>=0; lane--) {
      const r0=belts[lane], r1=belts[lane+1];
      const spin=frequency((r0+r1)*.5);
      const offset=lane*.347;
      for (let j=0; j<rails; j++) {
        const v=j/(rails-1);
        const radius = r0+v*(r1-r0);
        const rate = frequency(radius);
        const trace = circularOrbit(radius,cosine);
        for (let i=0; i<=resolution; i++) {
          const phase=i/resolution;
          const ray=trace(phase*tau,echo);
          if (j>0 && i>0) {
            const n=p/floats, l=n-resolution-1;
            faces[f++]=l-1; faces[f++]=l; faces[f++]=n;
            faces[f++]=n; faces[f++]=n-1; faces[f++]=l-1;
          }
          // Store angular material coordinates. delay differs on the two
          // images, so the echo follows its source instead of mirroring it.
          pts[p++]=(ray.x*cos-ray.y*sin)/shadow;
          pts[p++]=(ray.y*cos+ray.x*sin)/shadow;
          pts[p++]=phase+offset-rate*ray.delay/tau;
          pts[p++]=v;
          pts[p++]=spin/tau;
          pts[p++]=(rate-spin)/tau;
          pts[p++]=ray.shift;
          pts[p++]=ray.front;
          pts[p++]=lane;
          pts[p++]=Number(echo);
        }
      }
    }
  }
  return {pts,faces};
}

// The fallback renderer and the dust use uniformly spaced observer times.
// Inverting the light delay once also keeps point sources in step with the
// shaded surface when WebGL is available.
export function orbitPath(theme: Theme, radius: number, echo=false) {
  const { cosine,roll,clock } = view[theme];
  const cos=Math.cos(roll), sin=Math.sin(roll);
  const rate=frequency(radius);
  const project=circularOrbit(radius,cosine);
  const track=new Float32Array(resolution*3);
  let angle=0;
  let previous=project(angle,echo);
  let current=previous;
  let phase=-rate*current.delay, last=phase;
  for(let i=0;i<resolution;i++) {
    const t=i*tau/resolution;
    while (phase<=t) {
      previous=current;
      last=phase;
      angle+=tau/resolution;
      current=project(angle,echo);
      phase=angle-rate*current.delay;
    }
    const u=(t-last)/(phase-last);
    const x=previous.x+(current.x-previous.x)*u;
    const y=previous.y+(current.y-previous.y)*u;
    track[i*3]=(x*cos-y*sin)/shadow;
    track[i*3+1]=(y*cos+x*sin)/shadow;
    track[i*3+2]=previous.shift+(current.shift-previous.shift)*u;
  }
  return { track,rate:rate*clock/tau };
}

export function samplePath(path: Float32Array, phase: number, point: Float32Array) {
  const at=(phase-Math.floor(phase))*resolution;
  const i=Math.floor(at), fraction=at-i;
  const a=i*3, b=(i+1)%resolution*3;
  for(let j=0;j<3;j++) point[j]=path[a+j]+(path[b+j]-path[a+j])*fraction;
}
