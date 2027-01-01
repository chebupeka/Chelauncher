import { artImage, centres, landingPlate } from "./art";
import { band, beacons } from "./orbits";
import { themes, type Theme } from "./theme";

import { floats } from "./disk";
import { diskData } from "./orbitData";
import { vertex, fragment } from "./skyShader";

// A column holds the height, width and visibility of the painted ribbon.
const cols = 224, rows = 126;
const embers = [[135,414,29],[368,360,35],[527,562,20],[1024,98,21],
  [1204,157,31],[1285,453,25],[1348,73,16]];
// The opposite arm is painted obliquely in C. Measure arc length along
// each illustration; scrolling in screen X would cut across the curls.
// Knots are (x, y, half width) ordered in the direction of the current.
const rearKnots = {
  C:[[958,399,11],[1080,350,18],[1177,294,34],[1232,241,47],[1243,189,50],
     [1208,150,52],[1134,126,56],[1040,130,49],[947,147,39],[844,178,35],
     [752,213,31],[679,253,23],[630,297,20],[611,352,11]],
  A:[[1531,630,74],[1443,549,110],[1323,486,137],[1166,424,130],[956,354,100],
     [802,314,79],[619,259,114],[451,224,129],[329,221,108],[260,261,64]],
  B:[[1496,237,45],[1350,275,67],[1219,301,60],[1115,277,49],[1002,216,54],
     [914,184,51],[827,196,63],[731,214,58],[634,277,48],[579,349,45],[513,394,26]],
};

// Fit one coordinate system per plate. Distances are computed on the mesh,
// never as a time-dependent displacement of the original painting.
function coordinates(theme: Theme, vertices: Float32Array) {
  const knots=rearKnots[theme];
  const distances=new Float32Array((cols+1)*(rows+1)).fill(Infinity);
  for (let n=0;n<distances.length;n++) vertices[n*floats+9]=4;
  let length=0;
  let [x,y,width]=knots[0];
  for(let i=1;i<knots.length;i++) {
    const a=knots[Math.max(0,i-2)], b=knots[i-1], c=knots[i], d=knots[Math.min(knots.length-1,i+1)];
    for(let s=1;s<=6;s++) {
      const t=s/6;
      const knot=(k:number)=>b[k]+(c[k]-b[k])*t*t*(3-2*t)+
        .5*t*(1-t)*((1-t)*(c[k]-a[k])-t*(d[k]-b[k]));
      const nx=knot(0), ny=knot(1), nw=knot(2);
      const du=nx-x, dv=ny-y;
      const size=Math.hypot(du,dv);
      const span=Math.max(nw,width)*2.1+size;
      const left=Math.max(0,Math.floor((x-span)*cols/1672));
      const right=Math.min(cols,Math.ceil((x+span)*cols/1672));
      const top=Math.max(0,Math.floor((y-span)*rows/941));
      const bottom=Math.min(rows,Math.ceil((y+span)*rows/941));
      for(let j=top;j<=bottom;j++) for(let k=left;k<=right;k++) {
        const pos=j*(cols+1)+k;
        const u=k*1672/cols-x, v=j*941/rows-y;
        const f=Math.min(1,Math.max(0,(u*du+v*dv)/(size*size)));
        const squared=(u-f*du)**2+(v-f*dv)**2;
        if(squared>=distances[pos]) continue;
        distances[pos]=squared;
        vertices[pos*floats+8]=length+size*f;
        vertices[pos*floats+9]=(du*v<dv*u ? -1 : 1)*Math.sqrt(squared)/(width+f*(nw-width));
      }
      length+=size;
      x=nx; y=ny; width=nw;
    }
  }
}


function relief(theme: Theme) {
  const values = new Float32Array((cols+1)*(rows+1)*floats);
  for (let i=0;i<=cols;i++) {
    const x = i*1672/cols;
    const y = band(theme,x);
    const reach = Math.min(1,Math.abs(x-835)/685);
    const thickness = theme==="A" ? 21+reach*39 : 36+reach*71;
    const strength = theme==="A" ? Math.min(1,Math.max(0,(998-x)/177)) :
      theme==="C" ? Math.min(1,Math.max(0,(1540-x)/225)) : 1;
    for (let j=0;j<=rows;j++) {
      const py=j*941/rows, offset=(j*(cols+1)+i)*floats;
      values.set([x,py,y,thickness,strength],offset);
      if (theme!=="A") for (const [sx,sy,size] of beacons[theme]) {
        const d=(sx-x)**2+(sy-py)**2;
        if (d<4600) values.set([x-sx,py-sy,1-Math.max(0,d-size*size*2)/4600],offset+5);
      }
      if (theme==="B") for (const [sx,sy,size] of embers) {
        const dx = x-sx, dy = py-sy;
        if (Math.abs(dx)>size+48 || Math.abs(dy)>58) continue;
        const along = Math.max(0,Math.abs(.916*dx-.4*dy)-size);
        const across = Math.max(0,Math.abs(.4*dx+.916*dy)-7);
        const d = Math.hypot(along,across);
        if (d<42) values.set([sx*.014,0,d/42-1],offset+5);
      }
    }
  }
  coordinates(theme,values);
  return values;
}

function triangles() {
  const indices = new Uint16Array(cols*rows*6);
  let index = 0;
  for (let j=0;j<rows;j++) for (let i=0;i<cols;i++) {
    const n=j*(cols+1)+i, v=n+cols+1;
    indices.set([n,v,n+1,n+1,v,v+1],index);
    index+=6;
  }
  return indices;
}

const sections = { sky:0, tunnel:1, dawn:2, stamp:3, landing:3, planet:5 } as const;
type Section = keyof typeof sections;

// Keep one backing size through the entire camera move. Changing it at a
// portal boundary forces the compositor to reallocate the drawing buffer.
export const resolution = (p: CanvasRenderingContext2D) => Math.max(p.canvas.width*1.03,p.canvas.height*1.84);

type View = {
  dx?: number; dy?: number;
  bearing?: number;
  fall?: number[];
  throat?: [number,number];
  transit?: number[];
  sunlight?: number[];
};

export type Lens = {
  render: (theme: Theme, part: Section, t: number, width: number, drive?: number,
           view?: View) => HTMLCanvasElement | null;
  warm: (theme: Theme) => void;
  dispose: () => void;
};

// Only keep textures for the current route, even after visiting all themes.
// On device loss keep the CPU orbits and the original plate on screen.
export function createLens(): Lens | null {
  const canvas = document.createElement("canvas");
  const gl = canvas.getContext("webgl2", {
    alpha:true, antialias:false, depth:false, stencil:false, powerPreference:"low-power",
  });
  if (!gl) return null;
  const program = gl.createProgram();
  return program ? projection(canvas,gl,program) : null;
}

function projection(canvas: HTMLCanvasElement, gl: WebGL2RenderingContext, program: WebGLProgram): Lens | null {
  const buffer = gl.createBuffer(), index = gl.createBuffer();
  const gas = gl.createVertexArray();
  const disk = gl.createBuffer(), faces = gl.createBuffer();
  let count = 0;
  let paint: WebGLTexture | null = null;
  const textures = new Map<Section, WebGLTexture>();
  function release() {
    for (const texture of textures.values()) gl.deleteTexture(texture);
    textures.clear();
  }
  let active: Theme | null = null;
  let ready = false, disposed = false;
  function dispose() {
    if (disposed) return;
    disposed = true;
    release();
    gl.deleteTexture(paint);
    gl.deleteVertexArray(gas);
    gl.deleteBuffer(disk);
    gl.deleteBuffer(faces);
    gl.deleteBuffer(buffer);
    gl.deleteBuffer(index);
    gl.deleteProgram(program);
    canvas.width = canvas.height = 1;
  }
  if (!buffer || !index || !gas || !disk || !faces) { dispose(); return null; }
  for (const [type,source] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]] as const) {
    const shader = gl.createShader(type);
    if (!shader) { dispose(); return null; }
    gl.shaderSource(shader,source);
    gl.compileShader(shader);
    gl.attachShader(program,shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  const parallel = gl.getExtension("KHR_parallel_shader_compile");
  function uniform(name: string) { return gl.getUniformLocation(program,name); }
  let uniforms: Record<string, WebGLUniformLocation | null>;
  function attributes(points: WebGLBuffer | null, triangles: WebGLBuffer | null) {
    gl.bindBuffer(gl.ARRAY_BUFFER,points);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,triangles);
    for(const [i,n,offset] of [[0,2,0],[1,3,8],[2,3,20],[3,2,32]]) {
      gl.enableVertexAttribArray(i);
      gl.vertexAttribPointer(i,n,gl.FLOAT,false,floats*4,offset);
    }
  }
  function init() {
    if (parallel && !gl.getProgramParameter(program,parallel.COMPLETION_STATUS_KHR)) return false;
    if (!gl.getProgramParameter(program,gl.LINK_STATUS)) {
      console.warn("Prism projection unavailable", gl.getProgramInfoLog(program));
      dispose();
      return false;
    }
    gl.useProgram(program);
    uniforms = Object.fromEntries(["time","theme","drive","core","eye","bearing","settle","title","fall","throat","transit","sunlight","section","massTime","matter","brushReady"].map(k=>[k,uniform(k)]));
    gl.bindVertexArray(gas);
    attributes(disk,faces);
    gl.bindVertexArray(null);
    attributes(buffer,index);
    gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,triangles(),gl.STATIC_DRAW);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL,true);
    ready = true;
    return true;
  }
  function bind(part: Section | 'matter', image: HTMLImageElement | HTMLCanvasElement) {
    const cached = part==='matter' ? paint : textures.get(part);
    if (cached) {
      gl.bindTexture(gl.TEXTURE_2D,cached);
      return true;
    }
    const texture = gl.createTexture();
    if (!texture) return false;
    if (part==='matter') paint=texture;
    else textures.set(part,texture);
    gl.bindTexture(gl.TEXTURE_2D,texture);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
    gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,image);
    if (part==="matter" || part==="tunnel" || part==="planet") {
      gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR_MIPMAP_LINEAR);
    }
    if (gl.getError()!==gl.NO_ERROR) { dispose(); return false; }
    return true;
  }
  function brush() {
    const source=artImage("radiance");
    if (!source) return false;
    if (!paint) {
      gl.activeTexture(gl.TEXTURE1);
      const ok=bind("matter",source);
      gl.activeTexture(gl.TEXTURE0);
      if (!ok) return false;
      gl.uniform1i(uniforms.matter,1);
      gl.uniform1i(uniforms.brushReady,1);
    }
    return true;
  }
  function material(theme: Theme) {
    if (!brush()) return;
    gl.bindVertexArray(gas);
    if (!count) {
      const mesh=diskData(theme);
      count=mesh.faces.length;
      gl.bindBuffer(gl.ARRAY_BUFFER,disk);
      gl.bufferData(gl.ARRAY_BUFFER,mesh.pts,gl.STATIC_DRAW);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,mesh.faces,gl.STATIC_DRAW);
    }
    gl.uniform1i(uniforms.section,4);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE,gl.ONE_MINUS_SRC_ALPHA);
    gl.drawElements(gl.TRIANGLES,count,gl.UNSIGNED_SHORT,0);
    gl.disable(gl.BLEND);
    gl.bindVertexArray(null);
  }
  // Spread uploads over quiet frames on the home screen. A launch can
  // always request a layer immediately, including before the warmup.
  function warm(theme: Theme) {
    if (disposed || !ready || active!==theme || gl.isContextLost()) return;
    for (const part of ["tunnel","dawn","planet","landing"] as const) {
      if (textures.has(part)) continue;
      const image = part==='landing' ? landingPlate(theme) : artImage(part==="planet"?"tempest":themes[theme][part]);
      if (image) { bind(part,image); return; }
    }
  }
  function render(theme: Theme, part: Section, t: number, width: number, drive=0, view?: View) {
    const key=themes[theme][part==="landing" || part==="planet" ? "sky" : part];
    const image=part==="landing" ? landingPlate(theme) : artImage(part==="planet"?"tempest":key);
    if (!image || disposed || gl.isContextLost() || (!ready && !init())) return null;
    const w = Math.min(1672,Math.max(656,Math.ceil(width/64)*64));
    if (canvas.width!==w) {
      canvas.width = w;
      canvas.height = Math.round(w*941/1672);
      gl.viewport(0,0,w,canvas.height);
    }
    if (active!==theme) {
      release();
      count=0;
      gl.bindBuffer(gl.ARRAY_BUFFER,buffer);
      gl.bufferData(gl.ARRAY_BUFFER,relief(theme),gl.STATIC_DRAW);
      gl.uniform1i(uniforms.theme, theme==="A" ? 0 : theme==="B" ? 1 : 2);
      active=theme;
    }
    if (!bind(part,image)) return null;
    const [cx,cy] = centres[key];
    const radius = part==="stamp" ? (theme==="A" ? 50 : 159) : themes[theme].radius;
    gl.uniform3f(uniforms.core,cx,cy,radius);
    gl.uniform1i(uniforms.section,sections[part]);
    gl.uniform1f(uniforms.time,t);
    gl.uniform1f(uniforms.massTime,t*diskData(theme).clock);
    gl.uniform1f(uniforms.drive,drive);
    gl.uniform2f(uniforms.eye,view?.dx ?? 0,view?.dy ?? 0);
    gl.uniform4fv(uniforms.fall,view?.fall ?? [0,0,0,0]);
    if (part==="tunnel") gl.uniform2fv(uniforms.throat,view?.throat ?? [0,0]);
    if (view?.transit && view.sunlight) {
      if (!brush()) return null;
      gl.uniform4fv(uniforms.transit,view.transit);
      gl.uniform4fv(uniforms.sunlight,view.sunlight);
    }
    const bearing=view?.bearing ?? 1;
    gl.uniform1f(uniforms.bearing,4*bearing*(1-bearing));
    gl.uniform1f(uniforms.settle,bearing);
    if (part==="sky" && bearing<1) {
      const title=landingPlate(theme);
      gl.activeTexture(gl.TEXTURE2);
      const ok=title && bind("landing",title);
      gl.activeTexture(gl.TEXTURE0);
      if (!ok) return null;
      gl.uniform1i(uniforms.title,2);
    } else gl.uniform1i(uniforms.title,0);
    if (view?.fall || view?.throat || bearing<1) gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawElements(gl.TRIANGLES,cols*rows*6,gl.UNSIGNED_SHORT,0);
    if (part==="sky" || part==="stamp" || part==="landing") material(theme);
    return canvas;
  }
  return { render,warm,dispose };
}
