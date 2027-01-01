// Schwarzschild light rays in units G = M = c = 1. The camera looks
// from the +Z side. This is the geometrical model behind the painted
// disk, not a spectral simulation. See docs/prism.md for the conventions.
const turn = Math.PI*2;
export const shadow = Math.sqrt(27);
export const stable = 6;
export const frequency = (radius: number) => 1 / (radius*Math.sqrt(radius));

const steps = 320;
const step = turn/steps;
const rays = 1536;
const stride = rays+1;

// Sample more densely around the critical impact parameter. Even the
// returning image of the far face occupies a few pixels in the launcher.
function impact(i: number) {
  if (i<256) return i*(5/256);
  if (i<768) return 5+(i-256)/512;
  return 6+(i-768)*(34/768);
}

let field: Float32Array | undefined;
function trace() {
  const values = new Float32Array(stride*(steps+1));
  for (let j=1; j<=steps; j++) values[j*stride]=.5;
  // Integrate u=1/r against the azimuth in the plane of the null geodesic.
  // u(0)=0, u'(0)=1/b, u''=3u²-u. Stop at the horizon or escape to infinity.
  const acceleration = (u: number) => u*(3*u-1);
  for (let i=1; i<=rays; i++) {
    let u=0, v=1/impact(i);
    for (let j=1; j<=steps; j++) {
      const a = acceleration(u);
      const b = acceleration(u+step*.5*v);
      const c = acceleration(u+step*.5*(v+step*.5*a));
      const d = acceleration(u+step*(v+step*.5*b));
      u += step*(v+step*(a+b+c)/6);
      v += step*(a+2*b+2*c+d)/6;
      if (u<=0) break;
      if (u>=.5) {
        for (; j<=steps; j++) values[j*stride+i]=.5;
        break;
      }
      values[j*stride+i]=u;
    }
  }
  return values;
}

// Invert a ray at fixed azimuth. The direct and bent images use the
// very same solution, with different angular distances to the observer.
function image(row: number, u: number) {
  if (row===0) return 0;
  const data = field ??= trace();
  const base = row*stride;
  let lo=0, hi=rays;
  while (hi-lo>1) {
    const mid = (lo+hi)>>1;
    if (data[base+mid]>u) lo=mid;
    else hi=mid;
  }
  const f=(data[base+lo]-u)/(data[base+lo]-data[base+hi]);
  return impact(lo)+(impact(hi)-impact(lo))*f;
}

export function lightCone(radius: number) {
  const b = new Float64Array(steps+1);
  const delay = new Float64Array(steps+1);
  for (let j=1; j<=steps; j++) {
    b[j] = image(j,1/radius);
    // Fermat's principle gives dT/dψ = b. Only differences along a single
    // orbit matter. Set the radial direct ray's arrival time to zero.
    delay[j] = delay[j-1]+step*(b[j]+b[j-1])*.5;
  }
  return (angle: number) => {
    const at = Math.min(steps,Math.max(0,angle/step));
    const i = Math.min(steps-1,Math.floor(at)), k=at-i;
    return {
      impact:b[i]+(b[i+1]-b[i])*k,
      delay:delay[i]+(delay[i+1]-delay[i])*k,
    };
  };
}

export type OrbitPoint = {
  x: number; y: number; shift: number; delay: number; front: number;
};

export function circularOrbit(radius: number, cosine: number) {
  const cone = lightCone(radius);
  const sine = Math.sqrt(1-cosine*cosine);
  const speed = frequency(radius);
  const gravity = Math.sqrt(1-3/radius);
  return (angle: number, secondary=false): OrbitPoint => {
    const x = Math.cos(angle), y=cosine*Math.sin(angle);
    const front = sine*Math.sin(angle);
    const psi = Math.acos(front);
    const ray = cone(secondary ? turn-psi : psi);
    const k = (secondary ? -1 : 1)*ray.impact/Math.hypot(x,y);
    // Clockwise in disk coordinates. At negative X the gas approaches us.
    // The projected angular momentum includes the deflection of the ray.
    const shift = gravity / (1+speed*sine*x*k);
    return { x:x*k, y:y*k, shift, delay:ray.delay, front };
  };
}
