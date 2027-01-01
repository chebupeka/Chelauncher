import { artImage, centres, landingPlate, moon, wisp } from "./art";
import { type Pen, black, ease, mix, glint, starField, tau } from "./cel";
import { resolution, type Lens } from "./lens";
import { orbitLight } from "./orbits";
import { themes, defaultTheme, type Theme } from "./theme";

export type Frame={x:number;y:number;width:number;angle:number};
export type Landing = "intro" | "menu" | "panorama";

// The last frame in the launcher, the native loading screen and the
// title share a single composition. The stock panorama has centred buttons.
const angles={A:-.14,B:-.195,C:.244};
export function arrivalPose(w:number,h:number,type:Landing,theme:Theme):Frame {
  const centre=type==="panorama";
  return {
    x:w*(centre ? .87 : .786),
    y:h*(centre ? .487 : .458),
    width:centre ? Math.min(w*.51,h*.86) : Math.min(w*.94,h*1.53),
    angle:angles[theme],
  };
}

// A quiet distant sky and a nearer bank of cloud. Both extend past the
// window edge. Nothing is spawned or recycled in front of the camera.
export function menuSky(p: Pen, w: number, h: number, theme: Theme=defaultTheme) {
  const scale=Math.max(w/1920,h/1080);
  p.save();
  p.fillStyle=black;
  p.fillRect(0,0,w,h);
  p.translate(w/2,h/2);
  p.scale(scale,scale);
  starField(p,1920,1080,.82,4);
  for (const [x,y,size,cell,angle] of [
    [-817,579,980,3,.32],[-737,-600,1050,0,.19],
  ]) {
    p.save();
    p.translate(x,y);
    p.rotate(angle);
    p.globalAlpha*=.73;
    wisp(p,cell,size,theme);
    p.restore();
  }
  glint(p,-805,-288,9);
  glint(p,764,288,8,"#d1c4ff");
  p.restore();
}

// Keep the cloud bank from the exit of the tunnel in the foreground.
// It continues past both window edges. Feather the margins facing the sky.
let coast: { theme:Theme; image:HTMLCanvasElement } | undefined;
function foreground(theme: Theme) {
  if (coast?.theme===theme) return coast.image;
  const dawn=artImage(themes[theme].dawn);
  if (!dawn) return null;
  const image=document.createElement("canvas");
  image.width=768;
  image.height=512;
  const q=image.getContext("2d");
  if (!q) return null;
  q.drawImage(dawn,904,429,768,512,0,0,768,512);
  q.globalCompositeOperation="destination-in";
  for (const vertical of [false,true]) {
    const ramp=q.createLinearGradient(0,0,vertical?0:768,vertical?512:0);
    ramp.addColorStop(vertical ? .13 : .025,"#0000");
    ramp.addColorStop(vertical ? .46 : .39,"#000");
    q.fillStyle=ramp;
    q.fillRect(0,0,768,512);
  }
  coast={theme,image};
  return image;
}

export function menuLayer(p: Pen, name: string, theme: Theme=defaultTheme) {
  if (name==="moon") moon(p,theme==="B" ? 2 : 1,100,theme);
  if (name==="shore") {
    const source=foreground(theme);
    if (source) p.drawImage(source,-384,-256);
  }
  if (name==="crown") {
    const source=landingPlate(theme);
    if (source) p.drawImage(source,-836,-470.5);
  }
}

// Cache the star field exactly as the native client does.
let sky: { theme:Theme; image:HTMLCanvasElement } | undefined;
export function menuBackdrop(theme: Theme) {
  foreground(theme);
  if (sky?.theme===theme) return sky.image;
  const image=document.createElement("canvas");
  image.width=1920;
  image.height=1080;
  const p=image.getContext("2d");
  if (!p) return null;
  menuSky(p,image.width,image.height,theme);
  sky={theme,image};
  return image;
}

// Both shots show the same object. Follow a change in bearing rather
// than spawning a second disk. Project yaw through the centre of the
// window and interpolate reciprocal distance to keep the horizon level.
export function bearing(w:number,h:number,start:Frame,home:Frame,u:number):Frame {
  const focus=Math.hypot(w,h)*.69;
  const yaw=Math.atan((start.x-w*.5)/focus);
  return {
    x:home.x+focus*Math.tan(yaw*(1-u)),
    y:mix(start.y,home.y,u)-.023*h*Math.sin(u*Math.PI),
    width:1/mix(1/start.width,1/home.width,u),
    angle:mix(start.angle,home.angle,u),
  };
}

export function destination(p: Pen, w: number, h: number, t: number, type: Landing,
                            theme: Theme=defaultTheme, lens?: Lens | null,
                            returning?: {u:number; draw:()=>void}) {
  const u=returning?.u ?? 0;
  const fixed=type==="panorama";
  const phase=fixed ? 0 : t*tau/48;
  const scale=Math.min(w/1150,h/744);
  const opacity=1-ease((u-.56)/.42);
  const bg=menuBackdrop(theme);

  p.save();
  p.globalAlpha*=opacity;
  if (!fixed) p.translate(10*scale*Math.cos(phase*2),6*scale*Math.sin(phase*3));
  p.translate(w*(.5-.036*u),h*.5);
  const cover=Math.max(w/1920,h/1080)*(fixed ? 1 : 1.024)*(1+.084*u);
  p.scale(cover,cover);
  if (bg && opacity>0) p.drawImage(bg,-960,-540);
  p.restore();

  if (returning) returning.draw();
  else {
    const frame=arrivalPose(w,h,type,theme);
    const live=lens?.render(theme,"landing",t,resolution(p));
    const hero=live ?? landingPlate(theme);
    if (hero) {
      const [cx,cy]=centres[themes[theme].sky];
      p.save();
      p.translate(frame.x,frame.y);
      p.rotate(frame.angle);
      const k=frame.width/1672;
      p.scale(k,k);
      p.drawImage(hero,-cx,-cy,1672,941);
      if (!live && !fixed) orbitLight(p,t,0,theme);
      p.restore();
    }
  }

  if (fixed) {
    p.save();
    p.globalAlpha*=1-ease(u/.51);
    p.translate(w*(.095-.18*u),h*.31+scale*3);
    const r=scale*.34;
    p.scale(r,r);
    p.rotate(-.29);
    menuLayer(p,"moon",theme);
    p.restore();
  }

  p.save();
  p.globalAlpha*=opacity*.31;
  p.translate(w*(.846-.26*u)+scale*13*Math.sin(phase*2),
    h*(1.146+.16*u)+scale*7*Math.cos(phase*3));
  p.rotate(.222+.024*Math.sin(phase*2));
  const size=Math.max(w*.973,h*1.34)/768;
  p.scale(size,size);
  menuLayer(p,"shore",theme);
  p.restore();
}

// One intermediate exposure keeps the edges soft while the sky is
// smaller than the window. Cache it instead of filtering two full
// gradients and resampling the original frame on every software draw.
let reveal: {theme:Theme; image:HTMLCanvasElement} | undefined;
export function softMargin(theme:Theme) {
  if (reveal?.theme===theme) return reveal.image;
  const source=artImage(themes[theme].sky);
  if (!source) return null;
  const image=document.createElement("canvas");
  const w=image.width=1024, h=image.height=576;
  const q=image.getContext("2d");
  if (!q) return null;
  q.drawImage(source,0,0,w,h);
  q.globalCompositeOperation="destination-in";
  for (const axis of [0,1]) {
    const k=axis ? .097 : .081;
    const fade=q.createLinearGradient(0,0,axis?0:w,axis?h:0);
    fade.addColorStop(0,"#0000");
    fade.addColorStop(k,"#000");
    fade.addColorStop(1-k,"#000");
    fade.addColorStop(1,"#0000");
    q.fillStyle=fade;
    q.fillRect(0,0,w,h);
  }
  reveal={theme,image};
  return image;
}

export function homePlate(p:Pen,theme:Theme,u:number,source:HTMLCanvasElement) {
  const title=landingPlate(theme);
  const mid=softMargin(theme);
  const [x,y]=centres[themes[theme].sky];
  p.save();
  if (title && u<.82) {
    p.globalAlpha=1-ease((u-.69)/.13);
    p.drawImage(title,-x,-y);
  }
  if (u>.37 && u<.999) {
    p.globalAlpha=ease((u-.37)/.32);
    p.drawImage(mid ?? source,-x,-y,1672,941);
  }
  if (u>.959) {
    p.globalAlpha=ease((u-.959)/.04);
    p.drawImage(source,-x,-y);
  }
  p.restore();
}
