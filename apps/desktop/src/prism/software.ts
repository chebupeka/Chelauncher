import { type Pen, ease } from "./cel";
import { centres } from "./art";
import { themes, type Theme } from "./theme";
import type { Dive } from "./fall";

// Without WebGL, invert the same impact-parameter equation on a coarse
// grid. Interpolate source coordinates within each cell. Reading the
// decoded illustration once avoids a round trip on every animation frame.
type Surface=HTMLCanvasElement|HTMLImageElement;
const textures=new WeakMap<Surface,Int32Array>();
let cache: {p:Pen; frame:ImageData; pixels:Int32Array} | undefined;
const step=8;
const maxWidth=896;
const rowLength=2*(maxWidth/step+1);
const top=new Float32Array(rowLength),bottom=new Float32Array(rowLength);

function texture(image:Surface) {
  let pixels=textures.get(image);
  if (!pixels) {
    const canvas=document.createElement("canvas");
    const w=canvas.width=image.width, h=canvas.height=image.height;
    const p=canvas.getContext("2d",{willReadFrequently:true,alpha:false});
    if (!p) return;
    p.drawImage(image,0,0);
    try { pixels=new Int32Array(p.getImageData(0,0,w,h).data.buffer); }
    catch { return; }
    textures.set(image,pixels);
  }
  return pixels;
}

// Interpolate alternate pairs of bytes together. Each pair has eight
// spare bits of precision and the result preserves the native byte order.
function lerp(a:number,b:number,t:number) {
  const mask=0x00ff00ff;
  const rb=a&mask;
  const ga=(a>>>8)&mask;
  const redBlue=(rb<<8)+Math.imul((b&mask)-rb,t);
  const greenAlpha=(ga<<8)+Math.imul(((b>>>8)&mask)-ga,t);
  return ((redBlue>>>8)&mask)|(greenAlpha&~mask);
}

type Row=(row:Float32Array,y:number,width:number)=>void;
function render(image:Surface,width:number,height:number,ox:number,oy:number,hidden:number,compute:Row) {
  const src=texture(image);
  if (!src) return;
  if (!cache || cache.frame.width!==width || cache.frame.height!==height) {
    const canvas=document.createElement("canvas");
    canvas.width=width;
    canvas.height=height;
    const p=canvas.getContext("2d",{willReadFrequently:true});
    if (!p) return;
    const frame=p.createImageData(width,height);
    cache={p,frame,pixels:new Int32Array(frame.data.buffer)};
  }
  const {pixels,frame,p}=cache;
  const stride=image.width;
  // Fully covered cells have no contribution in front of the throat.
  const scaleX=stride/width, scaleY=image.height/height;
  const hidden2=hidden*hidden;
  if (hidden) pixels.fill(0);
  let a=top,b=bottom;
  compute(a,0,width);
  for(let y=0;y<height;y+=step) {
    compute(b,y+step,width);
    const dy=Math.abs((y+step/2)*scaleY-oy)+step/2*scaleY;
    for(let i=0,x=0;x<width;x+=step,i+=2) {
      if (hidden) {
        const dx=Math.abs((x+step/2)*scaleX-ox)+step/2*scaleX;
        if (dx*dx+dy*dy<hidden2) continue;
      }
      for(let j=0;j<step;j++) {
        const f=j/step;
        // 16.16 coordinates keep the inner loop in integer arithmetic.
        let u=((a[i]+(b[i]-a[i])*f)*65536)|0;
        let v=((a[i+1]+(b[i+1]-a[i+1])*f)*65536)|0;
        const du=(((a[i+2]+(b[i+2]-a[i+2])*f)*65536-u)/step)|0;
        const dv=(((a[i+3]+(b[i+3]-a[i+3])*f)*65536-v)/step)|0;
        let k=(y+j)*width+x;
        for(let l=0;l<step;l++,k++,u+=du,v+=dv) {
          const weight=(u>>>8)&255;
          const address=(v>>>16)*stride+(u>>>16);
          pixels[k]=lerp(lerp(src[address],src[address+1],weight),
            lerp(src[address+stride],src[address+stride+1],weight),(v>>>8)&255);
        }
      }
    }
    const last=a;a=b;b=last;
  }
  p.putImageData(frame,0,0);
  return p;
}

export function fallPlate(p:Pen,theme:Theme,view:Dive,source:HTMLCanvasElement) {
  const {sky,radius:core}=themes[theme];
  const [ox,oy]=centres[sky];
  const {radius,bank,open,tilt}=view;
  if (radius>1050) return;
  const w=Math.min(maxWidth,Math.max(512,128*Math.floor(p.canvas.width/128)));
  const h=w*9/16;
  const lip=theme==="A" ? .47 : theme==="B" ? .57 : .49;
  const roll=theme==="A" ? .31 : -.068;
  const q=render(source,w,h,ox,oy,open===1 ? radius-core*.12 : 0,(row,j)=>{
    const y=(j+.5)*941/h-oy;
    for(let i=0,x=0;x<=w;x+=step,i+=2) {
      const px=(x+.5)*1672/w-ox;
      const b=Math.max(.001,Math.hypot(px,y));
      const angle=bank*Math.min(1,radius/b)**2;
      const c=Math.cos(angle),s=Math.sin(angle);
      const nx=(c*px-s*y)/b,ny=(s*px+c*y)/b;
      const edge=core*(1-lip*tilt*ease((ny-roll*nx-.03)/.91));
      const r=Math.max(0,b-radius*(radius-edge)/b);
      row[i]=Math.max(0,Math.min(1670.99,ox-.5+r*nx));
      row[i+1]=Math.max(0,Math.min(939.99,oy-.5+r*ny));
    }
  });
  p.save();
  if (q && open>0) {
    q.save();
    q.scale(w/1672,h/941);
    q.globalCompositeOperation="destination-out";
    q.globalAlpha=open;
    const lip=q.createRadialGradient(ox,oy,radius-core*.12,ox,oy,radius);
    lip.addColorStop(0,"#000");
    lip.addColorStop(1,"#0000");
    q.fillStyle=lip;
    q.fillRect(0,0,1672,941);
    q.restore();
  } else if (!q && open>0) {
    // A cross-origin image can still be displayed on a tainted surface.
    p.beginPath();
    p.rect(-2400,-2400,4800,4800);
    p.moveTo(radius*open,0);
    p.arc(0,0,radius*open,0,Math.PI*2,true);
    p.clip("evenodd");
  }
  // The fast 8-bit filter can darken even an unchanged black field by
  // one level at the first nonzero opacity. Keep one filter for the dive.
  p.imageSmoothingQuality="medium";
  p.drawImage(q?.canvas ?? source,-ox,-oy,1672,941);
  p.restore();

  if(open<=0) return;
  const thick=core*.16;
  const glow=p.createRadialGradient(0,0,radius-thick*1.6,0,0,radius+thick*1.6);
  const light=theme==="A" ? "#44ffc0" : theme==="B" ? "#ff9742" : "#7f8fff";
  glow.addColorStop(0,light+"00");
  glow.addColorStop(.32,light+"81");
  glow.addColorStop(.41,"#71e6ff");
  glow.addColorStop(.48,"#ffffed");
  glow.addColorStop(.57,"#ffa263b8");
  glow.addColorStop(.69,light+"66");
  glow.addColorStop(1,light+"00");
  p.save();
  p.globalAlpha*=open;
  p.fillStyle=glow;
  p.fillRect(-1100,-1100,2200,2200);
  p.restore();
}
