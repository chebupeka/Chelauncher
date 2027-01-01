import { type Pen, black, paper, tau, clamp, ease, mix, glint } from "./cel";
import { flightPlate, painting } from "./art";
import { throughSpace } from "./current";
import { themes, defaultTheme, type Theme } from "./theme";
import { resolution, type Lens } from "./lens";

import { refract } from "./refraction";

// Apparent travel comes from the projected wall itself. The open part
// of the funnel and both faces of the prism stay completely clear.
function funnel(p: Pen, t: number, cycle: number, rush: number, span: number, theme: Theme, lens?: Lens | null, depth=1, aperture?:number) {
  const phase = t-cycle*period;
  // The flow of the painted wall and the rotation of the aperture share
  // a single handedness, even when the next gate is mirrored.
  const angle=.143-.061*phase-.096*rush+(cycle ? 0 : .53*(1-ease((phase-.67)/1.88)));
  const approach = 1.03+.16*ease((phase-1.6)/4.3)+.21*rush;
  const width = span*approach;
  const tunnel=themes[theme].tunnel;
  const throat: [number,number] | undefined=aperture ?
    [aperture*1672/width,1-ease((phase-1.24)/1.38)] : undefined;
  const live=lens?.render(theme,"tunnel",phase,resolution(p),rush,{throat});
  function wall() {
    p.save();
    if (cycle%2) p.scale(-1,1);
    p.rotate(angle);
    if (!live && throat) {
      const k=1/Math.sqrt(1+throat[1]*(310/throat[0])**2);
      p.scale(k,k);
    }
    painting(p,tunnel,width,live ?? flightPlate(tunnel));
    p.restore();
  }
  if (cycle && depth<.871) refract(p,theme,span,depth,(cycle+themes[theme].route)%2===0,wall);
  else wall();
}

type Point = [number,number];
const interp = (a: Point, b: Point, t: number): Point => [mix(a[0],b[0],t),mix(a[1],b[1],t)];
function polygon(p: Pen, points: Point[]) {
  p.beginPath();
  for (const [x,y] of points) p.lineTo(x,y);
  p.closePath();
}
function pane(p: Pen, colour: string, ...points: Point[]) {
  polygon(p,points);
  p.fillStyle = colour;
  p.fill();
}
const facets = [
  ["#11134e","#2e3998","#4db9ec","#89fff2","#f2faff"],
  ["#4f175c","#d44082","#ff8236","#ffea81","#fffbed"],
  ["#17134d","#6140b3","#a77cff","#f7aceb","#fff0ff"],
];

// Perspective projection of the two triangular faces, three bevels per edge.
// Clip the next view against the *back* aperture before painting the glass.
function glass(p: Pen, radius: number, left: number, inside: () => void, theme: Theme) {
  const angle = -.362*ease((left-.17)/3.74);
  const tilt = -.389*ease((left-.11)/3.2);
  const depth = mix(.79,.62,ease((left-.25)/1.9));
  function ring(scale: number, z: number) {
    const points: Point[] = [];
    for (let j=0;j<3;j++) {
      const a = j*tau/3-Math.PI/2 + angle;
      const x = Math.cos(a)*scale, y = Math.sin(a)*scale;
      const w = 1+z-.36*Math.sin(tilt)*x;
      points.push([radius*(x*Math.cos(tilt)+z*Math.sin(tilt))/w, radius*y/w]);
    }
    return points;
  }
  const front=ring(1,0), edge=ring(.88,0), back=ring(depth,.21);
  p.save();
  polygon(p,back);
  p.clip();
  inside();
  p.restore();
  p.save();
  p.lineJoin = "round";
  const weight = clamp(radius/127);
  for (let i=0;i<3;i++) {
    const j = (i+1)%3;
    const c = facets[(i+themes[theme].route)%3];
    const a = front[i], b = front[j], u = edge[i], v = edge[j], m = back[i], n = back[j];
    const point = interp(u,v, .55+.22*Math.sin(1.7*left+i));
    const flash = interp(a,b,.28);
    pane(p,c[0],a,b,n,m);
    pane(p,c[1],u,v,n,m);
    pane(p,c[2],u,point,m);
    pane(p,c[3],a,b,v,u);
    pane(p,c[4],a,flash,u);
    pane(p,c[2],flash,b,point);
    pane(p,c[4],point,b,v);
    pane(p,c[3],point,n,v);
    pane(p,c[0],interp(u,v,.4),n,interp(m,n,.59));
    pane(p,c[4],m,interp(m,n,.6),interp(m,point,.19));
    pane(p,paper,interp(a,b,.23),interp(a,b,.34),interp(u,v,.19));
    // Each bevel catches a different slice of the surrounding painting.
    p.save();
    polygon(p,[a,b,n,m]);
    p.clip();
    p.globalCompositeOperation = "screen";
    p.globalAlpha *= .63;
    p.rotate(tau*i/3 + 1.36 - left*.51);
    painting(p,themes[theme].tunnel,radius*3.2);
    p.restore();
    const tip = interp(u,v,.16);
    if (radius > 48) glint(p,tip[0],tip[1],weight*ease((radius-48)/41)*(10+3*Math.sin(left*4+i)), c[4]);
  }
  p.lineWidth = 2.4*weight;
  p.strokeStyle = paper;
  polygon(p,front);p.stroke();
  p.lineWidth = 2*weight;
  polygon(p,back);p.stroke();
  p.restore();
}

export const gateTime = 7.05;
const period = 24;

function gateRadius(left: number, span: number) {
  const zoom = .5*(2.26-left)+.57*Math.max(0,2-left)**2;
  return 141*ease((5.04-left)/2.52)*Math.exp(zoom)*Math.max(1,span/2000);
}

export function journey(p: Pen, travel: number, span: number, theme: Theme=defaultTheme,
                        lens?: Lens | null, aperture?:number) {
  const cycle=Math.floor((travel-gateTime)/period)+1;
  const end=gateTime+period*cycle;
  const left=end-travel;
  const curve = ease((left-1)/5)*ease((period-left)/3.3);
  const rush = 1-ease((left-.2)/2.5);
  const drift = curve*ease((travel-2.34)/1.26);

  p.save();
  const bank = (cycle%2 ? 1 : -1)*drift;
  const routeAngle = (period-left)*tau/period;
  const axis={x:42*Math.sin(routeAngle)*bank, y:24*Math.cos(routeAngle)*drift};
  p.translate(axis.x,axis.y);
  p.rotate(-.048*bank*Math.sin(routeAngle));

  const crossing = cycle===0 || left<5.4;
  const clear = !crossing && left>=10.1;
  const radius = gateRadius(left,span);
  const inside = () => {
    p.fillStyle=black;
    p.fillRect(-span,-span,2*span,2*span);
    const route = themes[theme].route;
    const pass = crossing ? cycle : cycle-1;
    throughSpace(p, travel-period*pass, pass+route,span,theme,lens);
  };
  if (clear || (crossing && radius>span*1.84)) {
    inside();
    p.restore();
    return axis;
  }

  const depth = crossing ? 1 : 1-clamp((left-5.4)/4.7);
  if (depth<.771) inside();
  if (depth>0) funnel(p, travel, cycle, rush, span,theme,lens,depth,aperture);
  if (radius<54) glint(p,0,0,16*ease((depth-.52)/.36)*ease((travel-1.13)/.96)*(1-ease(radius/54)));
  if (radius>0) glass(p,radius,left,inside,theme);
  p.restore();
  return axis;
}
