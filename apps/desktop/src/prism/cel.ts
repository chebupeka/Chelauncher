// Small animated accents shared by the illustrations and the in-game sky.
export type Pen = CanvasRenderingContext2D;
export const black = "#030303";
export const paper = "#fffbe9";
export const spectrum = ["#ff4169", "#ff884c", "#ffe674", "#8ffa9b", "#29f2dc", "#36bcff", "#7564ff", "#ee70ff"];
export const tau = 2 * Math.PI;
export const clamp = (x: number) => Math.min(1, Math.max(0, x));
export function ease(x: number) {
  const v = clamp(x);
  return v * v * (3 - 2 * v);
}
export function mix(a: number, b: number, t: number) {
  return a + (b - a) * t;
}
export function seeds(count: number, seed: number) {
  const pick = () => (seed = seed * 16807 % 2147483647) / 2147483647;
  return Array.from({ length: count }, () => [pick(), pick(), pick(), pick(), pick()]);
}

// Only literal outlines go in this cache. Animated geometry is drawn directly.
const cuts = new Map<string, Path2D>();
function path(d: string) {
  let shape = cuts.get(d);
  if (!shape) {
    shape = new Path2D(d);
    cuts.set(d, shape);
  }
  return shape;
}
export function fill(p: Pen, color: string, d: string) {
  p.fillStyle = color;
  p.fill(path(d));
}
export function dot(p: Pen, x: number, y: number, r: number, color: string) {
  p.fillStyle = color;
  p.beginPath();
  p.arc(x, y, r, 0, tau);
  p.fill();
}
export function sparkle(p: Pen, x: number, y: number, r: number, color = paper, turn = 0) {
  if (r < .08) return;
  p.save();
  p.translate(x, y);
  if (turn) p.rotate(turn);
  p.scale(r, r);
  fill(p, color, "M0-1.42C.12-.28 .22-.19 1.04 0C.24.14 .15.27 0 1.46C-.12.29-.19.18-1.06 0C-.21-.14-.14-.28 0-1.42");
  p.restore();
}
export function glint(p: Pen, x: number, y: number, r: number, color = "#ffda79") {
  sparkle(p, x, y, r, color);
  sparkle(p, x, y, r * .55, "#fff");
  dot(p, x, y, .21 * r, "#fff");
}

const dust = seeds(152, 907);
export function starField(p: Pen, w: number, h: number, scale: number, t: number, dx = 0, dy = 0,
                          hole?: [number,number,number]) {
  const opacity = p.globalAlpha;
  for (const [a,b,c,d,e] of dust) {
    let x = (a-.5)*w*1.08 + (c-.5)*dx*2;
    let y = (b-.5)*h*1.08 + (c-.5)*dy*2;
    let stretch = 0, visible = 1;
    if (hole) {
      // The apparent position of a point behind the disk is the outer
      // image of the lens equation. Close alignments become short arcs.
      const [cx,cy,radius] = hole;
      // Cross the field once. Wrap beyond the viewport, where both the
      // point and its deflected image are out of frame.
      const drift = ((a+t*(.0011+.0032*c))%1-.5)*w*1.28;
      const u = drift+(c-.5)*dx*2-cx;
      const v = y-cy;
      const distance = Math.hypot(u,v);
      if (distance<.001) continue;
      const radial = (distance+Math.sqrt(distance*distance+4*radius*radius))*.5;
      x = cx+u*radial/distance;
      y = cy+v*radial/distance;
      stretch = Math.max(0,1-distance/(radius*1.4));
      visible = ease(distance/(radius*.165));
    }
    const weight = (.64 + .32*Math.sin(t*.8 + c*51))*d;
    p.globalAlpha = opacity*(.16 + weight*.77)*visible;
    const r = Math.max(.5, (.38+c*1.22)*scale);
    const color = d > .81 ? spectrum[Math.floor(8*e)] : paper;
    if (hole && stretch>0) {
      const [cx,cy] = hole;
      const theta = Math.atan2(y-cy,x-cx);
      const distance = Math.hypot(x-cx,y-cy);
      const half = r*(1+11*stretch*stretch)/distance;
      p.strokeStyle = color;
      p.lineWidth = r*1.25;
      p.beginPath();
      p.arc(cx,cy,distance,theta-half,theta+half);
      p.stroke();
    } else if (e > .95) sparkle(p, x, y, r*2.7, color);
    else dot(p, x, y, r, color);
  }
  p.globalAlpha = opacity;
}
