// Leaves tumble along world-space XYZ paths, with a perspective camera and
// curved, lit surfaces. The final pass refracts them beneath the glass panels.
const leafVertex = `
attribute vec2 a_position;
uniform vec2 u_viewport;
uniform vec3 u_center;
uniform float u_size;
uniform vec3 u_rotation;
uniform vec2 u_tile;
uniform float u_time;
uniform float u_phase;
uniform mediump float u_snow;
varying vec2 v_uv;
varying vec3 v_normal;
varying vec3 v_world;
vec3 surface(vec2 point) {
  float curl=sin(point.x*3.14159)*cos(point.y*2.0)*0.13+point.y*point.y*0.20;
  float flutter=sin(point.y*5.0+u_time*2.3+u_phase)*point.x*point.x*0.14;
  return vec3(point*u_size,(curl+flutter)*u_size*(1.0-u_snow));
}
vec3 rotate(vec3 p) {
  float cx=cos(u_rotation.x), sx=sin(u_rotation.x);
  float cy=cos(u_rotation.y), sy=sin(u_rotation.y);
  float cz=cos(u_rotation.z), sz=sin(u_rotation.z);
  p=vec3(p.x,p.y*cx-p.z*sx,p.y*sx+p.z*cx);
  p=vec3(p.x*cy+p.z*sy,p.y,-p.x*sy+p.z*cy);
  p.xy=mat2(cz,sz,-sz,cz)*p.xy;
  return p;
}
void main() {
  vec3 p=surface(a_position);
  vec3 dx=surface(a_position+vec2(0.004,0.0))-p;
  vec3 dy=surface(a_position+vec2(0.0,0.004))-p;
  v_normal=rotate(normalize(cross(dx,dy)));
  v_world=u_center+rotate(p);
  // Keeping camera distance in W gives perspective-correct texture sampling.
  float distanceToCamera=900.0-v_world.z;
  gl_Position=vec4(v_world.x*1800.0/u_viewport.x,-v_world.y*1800.0/u_viewport.y,0.0,distanceToCamera);
  v_uv = (a_position + 0.5) * 0.496 + u_tile + 0.002;
}`;

const leafFragment = `
precision mediump float;
uniform sampler2D u_atlas;
uniform float u_opacity;
uniform mediump float u_snow;
varying vec2 v_uv;
varying vec3 v_normal;
varying vec3 v_world;
void main() {
  vec4 color = texture2D(u_atlas, v_uv);
  vec3 pigment=color.rgb/max(color.a,0.001);
  vec3 normal=normalize(v_normal);
  vec3 view=normalize(vec3(-v_world.xy,900.0-v_world.z));
  float facing=dot(normal,view);
  if (facing<0.0) {
    normal=-normal;
    // The reverse of a leaf is paler and less saturated.
    float luminance=dot(pigment,vec3(0.299,0.587,0.114));
    pigment=mix(pigment,vec3(luminance)*vec3(1.12,1.04,0.88),0.32)*1.10;
  }
  vec3 light=normalize(vec3(-0.45,-0.65,1.0));
  float diffuse=0.47+0.53*max(0.0,dot(normal,light));
  float sheen=pow(max(0.0,dot(reflect(-light,normal),view)),18.0)*0.08;
  if (u_snow > 0.5) {
    vec2 p = fract(v_uv * 2.0) - 0.5;
    float arm = 1.0;
    for (int i=0; i<3; i++) {
      float a=float(i)*1.0472;
      arm=min(arm, abs(p.x*cos(a)+p.y*sin(a)));
    }
    float alpha=(1.0-smoothstep(0.014,0.055,arm))*(1.0-smoothstep(0.22,0.36,length(p)));
    color=vec4(0.91,0.93,0.96,alpha);
    pigment=color.rgb;
    diffuse=1.0;
    sheen=0.0;
  }
  color.a *= u_opacity;
  color.rgb=(pigment*diffuse+sheen)*color.a;
  gl_FragColor = color;
}`;

const glassVertex = `
attribute vec2 a_position;
varying vec2 v_uv;
void main() { gl_Position=vec4(a_position,0.0,1.0); v_uv=a_position*0.5+0.5; }`;

const glassFragment = `
precision mediump float;
uniform sampler2D u_scene;
uniform vec2 u_viewport;
uniform vec4 u_panel;
uniform float u_radius;
uniform float u_glass;
varying vec2 v_uv;
void main() {
  if (u_glass < 0.5) {
    gl_FragColor=texture2D(u_scene,v_uv);
    return;
  }
  vec2 uv=v_uv;
  float blur=0.0;
  if (u_glass > 0.5) {
    vec2 pixel=vec2(uv.x,1.0-uv.y)*u_viewport;
    vec2 halfSize=u_panel.zw*0.5;
    vec2 local=pixel-u_panel.xy-halfSize;
    vec2 corner=abs(local)-(halfSize-vec2(u_radius));
    float distanceToEdge=length(max(corner,0.0))+min(max(corner.x,corner.y),0.0)-u_radius;
    if (distanceToEdge > 0.0) discard;
    float edge=exp(distanceToEdge/18.0);
    vec2 lens=local/max(halfSize,vec2(1.0));
    // The curved rim displaces the image more than the flat center.
    vec2 displacement=lens*(2.5+edge*10.0);
    displacement+=vec2(sin(pixel.y*0.026),cos(pixel.x*0.023))*1.8;
    uv+=vec2(displacement.x,-displacement.y)/u_viewport;
    blur=1.8+edge*1.7;
  }
  vec2 texel=vec2(blur)/u_viewport;
  vec4 color=texture2D(u_scene,uv)*0.28;
  color+=texture2D(u_scene,uv+vec2(texel.x,0.0))*0.12;
  color+=texture2D(u_scene,uv-vec2(texel.x,0.0))*0.12;
  color+=texture2D(u_scene,uv+vec2(0.0,texel.y))*0.12;
  color+=texture2D(u_scene,uv-vec2(0.0,texel.y))*0.12;
  color+=texture2D(u_scene,uv+texel)*0.06;
  color+=texture2D(u_scene,uv-texel)*0.06;
  color+=texture2D(u_scene,uv+vec2(texel.x,-texel.y))*0.06;
  color+=texture2D(u_scene,uv+vec2(-texel.x,texel.y))*0.06;
  gl_FragColor=color;
}`;

type GlassPanel = { rect: DOMRect; radius: number; clip: { left: number; top: number; right: number; bottom: number } };

// Spring petals tumble along the same path as autumn leaves, only smaller and slower; snow drifts.
export function startAtmosphere(canvas: HTMLCanvasElement, atlasUrl: string, season: "autumn" | "winter" | "spring"): () => void {
  const gl = canvas.getContext("webgl", { alpha: true, antialias: false, premultipliedAlpha: true, powerPreference: "low-power" });
  if (!gl) { canvas.dataset.renderer = "unavailable"; return () => {}; }
  const shaders: WebGLShader[] = [];
  const programs: WebGLProgram[] = [];
  const buffers: WebGLBuffer[] = [];
  const textures: WebGLTexture[] = [];
  let frame = 0;
  let disposed = false;
  let ready = season === "winter";
  let width = 1, height = 1, scale = 1;
  // The canvas keeps its size from an earlier run, but this run's scene texture starts empty.
  let sceneWidth = 0, sceneHeight = 0;
  let elapsed = 0, last = 0, painted = 0;
  let geometryDirty = true;
  let panels: GlassPanel[] = [];
  const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const image = new Image();

  function program(vertex: string, fragment: string) {
    const result = gl!.createProgram()!;
    programs.push(result);
    for (const [type, source] of [[gl!.VERTEX_SHADER, vertex], [gl!.FRAGMENT_SHADER, fragment]] as const) {
      const shader = gl!.createShader(type)!;
      shaders.push(shader); gl!.shaderSource(shader, source); gl!.compileShader(shader);
      if (!gl!.getShaderParameter(shader, gl!.COMPILE_STATUS)) throw new Error(gl!.getShaderInfoLog(shader) ?? "Atmosphere shader failed");
      gl!.attachShader(result, shader);
    }
    gl!.linkProgram(result);
    if (!gl!.getProgramParameter(result, gl!.LINK_STATUS)) throw new Error(gl!.getProgramInfoLog(result) ?? "Atmosphere program failed");
    return result;
  }
  function texture() {
    const result = gl!.createTexture()!;
    textures.push(result); gl!.bindTexture(gl!.TEXTURE_2D, result);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_MIN_FILTER, gl!.LINEAR);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_MAG_FILTER, gl!.LINEAR);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_WRAP_S, gl!.CLAMP_TO_EDGE);
    gl!.texParameteri(gl!.TEXTURE_2D, gl!.TEXTURE_WRAP_T, gl!.CLAMP_TO_EDGE);
    return result;
  }
  function buffer(vertices: number[]) {
    const result = gl!.createBuffer()!; buffers.push(result);
    gl!.bindBuffer(gl!.ARRAY_BUFFER, result); gl!.bufferData(gl!.ARRAY_BUFFER, new Float32Array(vertices), gl!.STATIC_DRAW);
    return result;
  }
  let leaf: WebGLProgram, glass: WebGLProgram;
  try { leaf = program(leafVertex, leafFragment); glass = program(glassVertex, glassFragment); }
  catch (error) {
    console.warn("Seasonal atmosphere could not start", error);
    shaders.forEach(s => gl.deleteShader(s)); programs.forEach(p => gl.deleteProgram(p));
    canvas.dataset.renderer = "unavailable"; return () => {};
  }
  const uniform = (p: WebGLProgram, name: string) => gl.getUniformLocation(p, name);
  const lu = Object.fromEntries(["u_viewport", "u_center", "u_size", "u_rotation", "u_tile", "u_atlas", "u_opacity", "u_snow", "u_time", "u_phase"].map(n => [n, uniform(leaf, n)]));
  const gu = Object.fromEntries(["u_viewport", "u_scene", "u_panel", "u_radius", "u_glass"].map(n => [n, uniform(glass, n)]));
  const mesh: number[] = [];
  for (let y=0; y<8; y++) for (let x=0; x<8; x++) {
    const a=x/8-.5, b=y/8-.5, c=(x+1)/8-.5, d=(y+1)/8-.5;
    mesh.push(a,b,c,b,a,d,a,d,c,b,c,d);
  }
  const leafMesh = buffer(mesh);
  const screen = buffer([-1,-1,1,-1,-1,1,-1,1,1,-1,1,1]);
  const atlas = texture();
  gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,1,1,0,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array([255,255,255,255]));
  const scene = texture();
  const framebuffer = gl.createFramebuffer()!;
  const particles = Array.from({ length: season === "autumn" ? 28 : season === "spring" ? 24 : 38 }, (_, i) => ({
    x: ((i*37+11)%101)/101, phase: ((i*19+7)%97)/97, depth: .58+(i%5)*.105,
    speed: season === "autumn" ? 31+(i%7)*4.7 : season === "spring" ? 21+(i%7)*3.6 : 19+(i%7)*3.4,
    size: season === "autumn" ? 21+(i%6)*2.2 : season === "spring" ? 18+(i%6)*2 : 9+(i%4)*3,
    rotation: i*2.399, tile: [i%2*.5, Math.floor(i%4/2)*.5],
    spinX: (i%2 ? 1 : -1)*(.75+(i%5)*.13),
    spinY: (i%3 ? -1 : 1)*(.62+(i%4)*.11),
    spinZ: (i%2 ? -1 : 1)*(.22+(i%3)*.09),
  }));

  function measure() {
    const bounds = canvas.getBoundingClientRect();
    width=bounds.width; height=bounds.height;
    // Bound GPU work on high-DPI displays; the layer is decorative.
    scale=Math.min(window.devicePixelRatio || 1, 1, 1600/Math.max(width,1));
    const w=Math.max(1,Math.round(width*scale)), h=Math.max(1,Math.round(height*scale));
    if (sceneWidth!==w || sceneHeight!==h) {
      canvas.width=w; canvas.height=h; sceneWidth=w; sceneHeight=h;
      gl!.bindTexture(gl!.TEXTURE_2D, scene); gl!.texImage2D(gl!.TEXTURE_2D,0,gl!.RGBA,w,h,0,gl!.RGBA,gl!.UNSIGNED_BYTE,null);
      gl!.bindFramebuffer(gl!.FRAMEBUFFER,framebuffer);
      gl!.framebufferTexture2D(gl!.FRAMEBUFFER,gl!.COLOR_ATTACHMENT0,gl!.TEXTURE_2D,scene,0);
      if (gl!.checkFramebufferStatus(gl!.FRAMEBUFFER)!==gl!.FRAMEBUFFER_COMPLETE) throw new Error("Atmosphere framebuffer is unavailable");
      gl!.bindFramebuffer(gl!.FRAMEBUFFER,null);
    }
    panels=Array.from(document.querySelectorAll<HTMLElement>("[data-glass]")).flatMap(element => {
      const rect=element.getBoundingClientRect();
      if (rect.width<1 || rect.height<1) return [];
      const scroller=element.closest(".modal-backdrop") ? null : element.closest(".page-scroll")?.getBoundingClientRect();
      const clip={left:Math.max(0,rect.left-bounds.left,scroller ? scroller.left-bounds.left : 0),top:Math.max(0,rect.top-bounds.top,scroller ? scroller.top-bounds.top : 0),right:Math.min(width,rect.right-bounds.left,scroller ? scroller.right-bounds.left : width),bottom:Math.min(height,rect.bottom-bounds.top,scroller ? scroller.bottom-bounds.top : height)};
      if (clip.right<=clip.left || clip.bottom<=clip.top) return [];
      return [{rect:new DOMRect(rect.left-bounds.left,rect.top-bounds.top,rect.width,rect.height),radius:parseFloat(getComputedStyle(element).borderTopLeftRadius)||0,clip}];
    });
    geometryDirty=false;
    canvas.dataset.glassPanels=String(panels.length);
  }
  function attribute(p: WebGLProgram, b: WebGLBuffer) {
    gl!.bindBuffer(gl!.ARRAY_BUFFER,b);
    const location=gl!.getAttribLocation(p,"a_position");
    gl!.enableVertexAttribArray(location); gl!.vertexAttribPointer(location,2,gl!.FLOAT,false,0,0);
  }
  function draw(timestamp: number) {
    frame=0;
    if (disposed || document.hidden || gl!.isContextLost()) return;
    if (!motion.matches) elapsed+=Math.min(last ? timestamp-last : 0,100)/1000;
    last=timestamp;
    if (timestamp-painted<1000/(season === "winter" ? 30 : 60)-1 && !geometryDirty) { frame=requestAnimationFrame(tick); return; }
    painted=timestamp;
    if (geometryDirty || timestamp%1000<40) measure();
    if (ready && width>0 && height>0) {
      gl!.viewport(0,0,canvas.width,canvas.height); gl!.disable(gl!.SCISSOR_TEST);
      gl!.bindFramebuffer(gl!.FRAMEBUFFER,framebuffer); gl!.clearColor(0,0,0,0); gl!.clear(gl!.COLOR_BUFFER_BIT);
      gl!.enable(gl!.BLEND); gl!.blendFunc(gl!.ONE,gl!.ONE_MINUS_SRC_ALPHA);
      gl!.useProgram(leaf); attribute(leaf,leafMesh); gl!.activeTexture(gl!.TEXTURE0); gl!.bindTexture(gl!.TEXTURE_2D,atlas);
      gl!.uniform1i(lu.u_atlas,0); gl!.uniform2f(lu.u_viewport,width,height); gl!.uniform1f(lu.u_snow,season === "winter" ? 1 : 0); gl!.uniform1f(lu.u_time,elapsed);
      const drifting=particles.map(p => {
        if (season === "winter") {
          const y=((p.phase*(height+180)+elapsed*p.speed*p.depth)%(height+180))-90;
          const x=p.x*width+Math.sin(elapsed*.32+p.rotation)*45+Math.sin(elapsed*.14+p.phase*9)*24;
          return { p,x:x-width*.5,y:y-height*.5,z:0,screenY:y,size:p.size*p.depth };
        }
        // A broad, slow depth orbit passes through the fall's smaller vortices.
        const z=-250+Math.sin(elapsed*(.43+p.phase*.13)+p.rotation)*235+Math.cos(elapsed*.87+p.rotation)*35;
        const perspective=900/(900-z);
        const span=(height+200)*1.65;
        const y=((p.phase*span+elapsed*p.speed)%span)-span*.5+Math.sin(elapsed*1.8+p.rotation)*9;
        const wind=Math.sin(elapsed*.38)*28+Math.sin(elapsed*.93)*11;
        const x=(p.x-.5)*width*1.3+Math.sin(elapsed*(.63+p.phase*.2)+p.rotation)*58+Math.cos(elapsed*1.4+p.rotation)*12+wind;
        return { p,x,y,z,screenY:height*.5+y*perspective,size:p.size };
      }).sort((a,b) => a.z-b.z);
      for (const { p,x,y,z,screenY,size } of drifting) {
        const edgeFade=Math.min(1,Math.max(0,(screenY+40)/40),Math.max(0,(height+40-screenY)/40));
        gl!.uniform3f(lu.u_center,x,y,z); gl!.uniform1f(lu.u_size,size); gl!.uniform1f(lu.u_phase,p.rotation);
        gl!.uniform3f(lu.u_rotation,
          p.rotation+elapsed*p.spinX+Math.sin(elapsed*2.1+p.rotation)*.42,
          p.rotation*.63+elapsed*p.spinY+Math.cos(elapsed*1.7+p.rotation)*.36,
          p.rotation*.41+elapsed*p.spinZ+Math.sin(elapsed*.8+p.rotation)*.52);
        gl!.uniform2f(lu.u_tile,p.tile[0],p.tile[1]); gl!.uniform1f(lu.u_opacity,(season === "winter" ? .4+p.depth*.24 : season === "spring" ? .72 : .66)*edgeFade);
        gl!.drawArrays(gl!.TRIANGLES,0,mesh.length/2);
      }
      gl!.bindFramebuffer(gl!.FRAMEBUFFER,null); gl!.disable(gl!.BLEND); gl!.clear(gl!.COLOR_BUFFER_BIT);
      gl!.useProgram(glass); attribute(glass,screen); gl!.bindTexture(gl!.TEXTURE_2D,scene);
      gl!.uniform1i(gu.u_scene,0); gl!.uniform2f(gu.u_viewport,width,height); gl!.uniform1f(gu.u_glass,0); gl!.drawArrays(gl!.TRIANGLES,0,6);
      gl!.enable(gl!.SCISSOR_TEST); gl!.uniform1f(gu.u_glass,1);
      for (const p of panels) {
        gl!.scissor(Math.floor(p.clip.left*scale),Math.floor((height-p.clip.bottom)*scale),Math.ceil((p.clip.right-p.clip.left)*scale),Math.ceil((p.clip.bottom-p.clip.top)*scale));
        gl!.uniform4f(gu.u_panel,p.rect.x,p.rect.y,p.rect.width,p.rect.height); gl!.uniform1f(gu.u_radius,p.radius);
        gl!.drawArrays(gl!.TRIANGLES,0,6);
      }
      gl!.disable(gl!.SCISSOR_TEST);
      canvas.dataset.renderer="webgl";
    }
    if (!motion.matches) frame=requestAnimationFrame(tick);
  }
  function tick(timestamp: number) {
    try { draw(timestamp); }
    catch (error) {
      cancelAnimationFrame(frame); frame=0;
      console.warn("Seasonal atmosphere stopped", error);
      canvas.dataset.renderer="unavailable";
    }
  }
  function invalidate() { geometryDirty=true; if (!frame && !disposed && !document.hidden) frame=requestAnimationFrame(tick); }
  function visibility() { if (document.hidden) { cancelAnimationFrame(frame); frame=0; last=0; } else invalidate(); }
  function contextLost(event: Event) { event.preventDefault(); cancelAnimationFrame(frame); frame=0; canvas.dataset.renderer="context-lost"; }
  const resize=new ResizeObserver(invalidate); resize.observe(canvas);
  const mutation=new MutationObserver(invalidate); mutation.observe(canvas.parentElement!,{childList:true,subtree:true,attributes:true,attributeFilter:["class","style"]});
  document.addEventListener("scroll",invalidate,true); document.addEventListener("visibilitychange",visibility);
  document.addEventListener("pointerover",invalidate); document.addEventListener("transitionend",invalidate); motion.addEventListener("change",invalidate);
  canvas.addEventListener("webglcontextlost",contextLost);
  image.onload=() => {
    if (disposed || gl!.isContextLost()) return;
    // A power-of-two upload allows mipmaps in WebGL 1. Small, edge-on leaves
    // then remain stable instead of shimmering as the full-size atlas shrinks.
    const source=document.createElement("canvas");
    source.width=source.height=2**Math.floor(Math.log2(Math.min(image.naturalWidth,image.naturalHeight,2048)));
    const context=source.getContext("2d");
    if (!context) { image.onerror?.(new Event("error")); return; }
    context.drawImage(image,0,0,source.width,source.height);
    gl!.bindTexture(gl!.TEXTURE_2D,atlas); gl!.pixelStorei(gl!.UNPACK_PREMULTIPLY_ALPHA_WEBGL,true);
    gl!.texImage2D(gl!.TEXTURE_2D,0,gl!.RGBA,gl!.RGBA,gl!.UNSIGNED_BYTE,source);
    gl!.generateMipmap(gl!.TEXTURE_2D); gl!.texParameteri(gl!.TEXTURE_2D,gl!.TEXTURE_MIN_FILTER,gl!.LINEAR_MIPMAP_LINEAR);
    const anisotropy=gl!.getExtension("EXT_texture_filter_anisotropic");
    if (anisotropy) gl!.texParameterf(gl!.TEXTURE_2D,anisotropy.TEXTURE_MAX_ANISOTROPY_EXT,Math.min(4,gl!.getParameter(anisotropy.MAX_TEXTURE_MAX_ANISOTROPY_EXT)));
    ready=true; invalidate();
  };
  image.onerror=() => { if (season !== "winter") { ready=false; cancelAnimationFrame(frame); frame=0; canvas.dataset.renderer="asset-unavailable"; } };
  image.src=atlasUrl;
  invalidate();
  return () => {
    disposed=true; cancelAnimationFrame(frame); resize.disconnect(); mutation.disconnect(); image.onload=null; image.onerror=null;
    document.removeEventListener("scroll",invalidate,true); document.removeEventListener("visibilitychange",visibility); document.removeEventListener("pointerover",invalidate);
    document.removeEventListener("transitionend",invalidate);
    motion.removeEventListener("change",invalidate); canvas.removeEventListener("webglcontextlost",contextLost);
    buffers.forEach(b=>gl!.deleteBuffer(b)); textures.forEach(t=>gl!.deleteTexture(t)); programs.forEach(p=>gl!.deleteProgram(p)); shaders.forEach(s=>gl!.deleteShader(s)); gl!.deleteFramebuffer(framebuffer);
    gl!.bindFramebuffer(gl!.FRAMEBUFFER,null); gl!.clearColor(0,0,0,0); gl!.clear(gl!.COLOR_BUFFER_BIT); canvas.dataset.renderer="stopped";
  };
}
