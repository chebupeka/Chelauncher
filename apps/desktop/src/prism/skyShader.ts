import { gasVertex, gasFragment } from "./matterShader";
import infall from "./infall.glsl?raw";
import caustic from "./caustic.glsl?raw";
import eclipse from "./eclipse.glsl?raw";

// The painted sky is projected onto a shallow relief. In the rest pose
// the projection and texture agree exactly. The orbit has its own tilted
// plane, the foreground ribbon crosses it, and clouds sit nearer the eye.
// Do the projection and lighting on vertices rather than per screen pixel.
export const vertex = `#version 300 es
precision highp float;
precision highp int;
layout(location=0) in vec2 pos;
layout(location=1) in vec3 trace;
layout(location=2) in vec3 star;
uniform vec3 core;
uniform vec2 eye;
uniform vec2 throat;
uniform float bearing;
uniform float settle;
uniform float time;
uniform float drive;
uniform int theme;
uniform int section;
out vec2 uv;
out vec2 prism;
out vec3 light;
const vec2 size = vec2(1672.,941.);
${gasVertex}
${infall}
float bell(float x) { return exp(-x*x); }
// The far end of each passage is pinned to the optical centre of its
// illustration. On the funnel wall the angular impulse travels forward
// along the axis. The near rim passes the eye faster than the far rim.
void passage(vec2 v, float r, float theta) {
  vec2 edges = min(pos, size-pos);
  float mask = smoothstep(0.,132.,min(edges.x, edges.y));
  float z = 1.;
  float shine = 0.;
  float split = 0.;
  if (section == 1) {
    // Points on a cylindrical wall under perspective, z = focal * R / r.
    float distance = 434./max(r,100.);
    float reach = smoothstep(91.,228.,r)*mask;
    // The projected wall grows and turns in one direction over the
    // whole approach. Only illumination is periodic.
    float radial = log(max(r,86.)/128.);
    stream=vec4(radial*.76-time*.273,.45+.26*sin(theta*3.-radial*1.63),reach,0.);
    // The rays through a spherical throat project the cylinder into a
    // disc. Distant paint remains sharp while the nearest wall recedes
    // behind the lip. The same geometry continues past the crossing.
    float wave = time*2.04 + distance*3.2;
    float arc = theta*3. + wave*.57;
    float turn = -(time-2.3)*.022*reach/(distance+.52);
    v = mat2(cos(turn),sin(turn),-sin(turn),cos(turn))*v;
    z -= ((time-2.5)*.021+drive*.027)*reach/(distance+.72);
    float crest = .5+.5*cos(wave+sin(arc)*1.78);
    if (throat.x>0.) {
      float closing=throat.y;
      z=sqrt(z*z+closing*(r*r+78800.)/(throat.x*throat.x));
      stream.w=mix(1.,mask,1.-smoothstep(1.59,2.38,time));
    } else stream.w=1.;
    shine = reach*(.224*crest*crest-.082);
    split = (.6+drive*1.16)*reach*crest*crest;
  } else if (section == 2) {
    // The star sits at infinity, with the nearer clouds rising beneath it.
    float reach = smoothstep(18.,504.,r)*mask;
    float trail = bell((v.y+.242*v.x)/89.)*(1.-smoothstep(-672.,-2.,v.x));
    stream=vec4(r*.00162-time*.223,.43+.25*sin(theta*2.-r*.0034),reach,trail);
    z -= clamp(.004*(time-3.),0.,.082)*reach*(1.-.84*trail);
    shine = .137*reach*sin(time+theta*2.-r*.009)+.22*trail*cos(time*3.6-r*.027);
    split = trail;
  } else {
    // Match the resting silhouette and the separate foreground of the
    // Java menu. The transparent plate can also appear on the splash.
    float arm=theme==0 ? 39.+v.x*.296 : theme==1 ? 90.-.148*v.x-.00018*v.x*v.x :
                                         105.+.215*v.x-58.*sin(v.x*.0054);
    split = bell((v.y-arm)/(41.+.09*abs(v.x)))*.8;
  }
  uv = pos/size;
  prism = v/r*split/size;
  light = vec3(1.+shine);
  gl_Position = vec4(((v/z+core.xy)/size-.5)*vec2(2.,-2.)*z,0.,z);
}

// The menu and Play share an optical centre during the return. Aim
// from above the near stream and bank around the far side. Foreground
// clouds pass the eye faster than the horizon. Keep the shadow round.
void orbitView() {
  if (bearing<=0.) return;
  vec2 v=(gl_Position.xy/gl_Position.w*vec2(.5,-.5)+.5)*size-core.xy;
  float r=length(v);
  float nearEdge=theme==0 ? 39.+v.x*.296 : theme==1 ? 90.-.148*v.x-.00018*v.x*v.x :
                                         105.+.215*v.x-58.*sin(v.x*.0054);
  float front=bell((v.y-nearEdge)/(74.+.13*abs(v.x)));
  float reach=smoothstep(core.z*1.09,core.z*1.94,r);
  vec2 edges=min(v+core.xy,size-core.xy-v);
  vec2 feather=smoothstep(vec2(0.),vec2(536.,387.),edges);
  float bank=smoothstep(324.,755.,r);
  float speed=(.34*front+.66*bank)*bearing*reach;
  float z=1.+bearing*reach*(.00018*v.x-.000069*v.y);
  vec2 q=vec2(v.x-106.*speed,v.y*(1.+.19*bearing*reach)+31.*speed);
  q=mix(v,q/z,feather);
  gl_Position.w=z;
  gl_Position.xy=((q+core.xy)/size-.5)*vec2(2.,-2.)*z;
}

void main() {
  limb=vec3(0.);
  if (section==4) { gasVertex(); if (fall.x>0.) infall(); orbitView(); return; }
  if (section==5) {
    uv=pos/size;
    gl_Position=vec4((uv-.5)*vec2(2.,-2.),0.,1.);
    lane=vec4(0.);
    stream=vec4(0.);
    prism=vec2(0.);
    light=vec3(1.);
    return;
  }
  lane=vec4(0.);
  stream=vec4(0.);
  float t = time;
  vec2 v = pos-core.xy;
  float r = max(length(v), .1);
  if (section != 0) {
    passage(v,r,atan(v.y,v.x+.01));
    if (section==3) orbitView();
    return;
  }
  float x = pos.x;
  float y = pos.y;
  bool jet = theme == 0;
  bool warm = theme == 1;
  float d = v.x * (jet ? .31 : warm ? -.145 : -.295);
  vec2 disk = vec2(v.x, (v.y-d) / (jet ? .243 : .32));
  float radius = max(1., length(disk));
  float outside = smoothstep(core.z-6.,core.z+54.,r);
  float rim = bell((y-trace.x-trace.y*.18)/trace.y)*trace.z;
  float accretion = bell(radius/(jet ? 1080. : 882.))*outside;
  float clouds;
  float plume = 0.;
  if (jet) {
    // The two banks, the jet and its cap are at different distances.
    clouds = max(smoothstep(612.,758.,y+.31*abs(v.x)-.04*v.x),
                 smoothstep(970.,1200.,x)*(1.-smoothstep(68.,205.,y)));
    clouds = max(clouds,.56*bell((y-.38*x-365.)/94.)*(1.-smoothstep(410.,670.,x)));
    clouds = max(clouds,.78*bell((y-310.)/54.)*smoothstep(1150.,1390.,x));
    float path = 1240.-(y-55.)*1.08+13.*sin(y*.018);
    plume = bell((x-path)/88.)*smoothstep(35.,132.,y)*(1.-smoothstep(300.,408.,y));
  } else if (warm) {
    clouds = smoothstep(708.,825.,y+.09*v.x+.26*abs(v.x));
  } else {
    clouds = max(smoothstep(804.,933.,y+max(.09*abs(v.x),.55*v.x)),
                 1.-smoothstep(186.,280.,y+x*.34));
    clouds = max(clouds, smoothstep(1338.,1520.,x)*smoothstep(254.,400.,y));
  }
  float depth = clouds*.93 + rim*.39 + accretion*clamp(disk.y/635.,-.48,.47);
  // Advect pigment along the measured strokes. All positions, including
  // the shadow and the distant horizon, stay in the same frame of reference.
  vec2 edge = min(pos, size-pos);
  float border = smoothstep(0.,97.,min(edge.x,edge.y));
  float parallax = depth*border*settle;
  float z = 1.-.022*parallax;
  vec2 projected = (v+eye*parallax)/z;
  uv = pos/size;
  gl_Position = vec4(((projected+core.xy)/size-.5)*vec2(2.,-2.)*z,0.,z);
  float along=v.x*(1.+.00000067*v.x*v.x)/900.;
  float arch=bell((r-core.z-25.)/(jet ? 40. : 66.));
  float nearEdge=bell((y-trace.x-trace.y*.18)/(trace.y*.93))*trace.z;
  float back=(1.-smoothstep(.85,1.73,abs(layer.y)))*smoothstep(0.,94.,layer.x);
  lane=vec4(along,(y-trace.x)/trace.y,layer.x/710.,layer.y);
  float keep=1.-abs(star.z);
  stream=vec4(trace.z,clouds,back,plume)*keep;
  // Left is approaching. A restrained tint preserves the palette of the
  // illustration while the projected layer carries the full frequency shift.
  float nearDisk=max(arch*.91,nearEdge);
  float approach=clamp(-v.x/(core.z*1.52),-1.,1.);
  vec3 colourBias=approach>0. ? vec3(.085,.18,.245) : vec3(.19,.178,.085);
  light=vec3(1.)+nearDisk*(approach*colourBias-.042);
  light*=1.+max(0.,star.z)*(.21*sin(2.26*t+x-star.x)-.11);
  light*=1.-min(0.,star.z)*(.27*cos(.055*x-.024*y-2.1*t));
  prism=mix(v/r,vec2(.04,-1.),rim)/size*nearDisk*(.35+1.23*drive);
  if (settle<.32) {
    float arm=theme==0 ? 39.+v.x*.296 : theme==1 ? 90.-.148*v.x-.00018*v.x*v.x :
                                         105.+.215*v.x-58.*sin(v.x*.0054);
    vec2 shift=v/r*bell((v.y-arm)/(41.+.09*abs(v.x)))*.8/size;
    prism=mix(shift,prism,smoothstep(0.,.32,settle));
  }
  infall();
  orbitView();
}`;

export const fragment = `#version 300 es
precision highp float;
precision highp int;
in vec2 uv;
in vec2 prism;
in vec3 light;
uniform sampler2D ink;
uniform sampler2D title;
uniform float settle;
uniform bool brushReady;
uniform vec3 core;
out vec4 colour;
uniform int section;
uniform int theme;
uniform float time;
${gasFragment}
${caustic}
${eclipse}

vec3 readStroke(sampler2D surface) {
  vec3 c=texture(surface,uv).rgb;
  c.r=texture(surface,uv+prism).r;
  c.b=texture(surface,uv-prism).b;
  return c;
}
vec4 menu(sampler2D surface) {
  float a=texture(surface,uv).a;
  vec3 plate=readStroke(surface)/max(.001,a);
  vec2 v=(uv*vec2(1672.,941.)-core.xy)*(1004./1672.);
  if (brushReady) plate=stampFlow(plate,v,time);
  return vec4(min(vec3(1.),plate)*a,a);
}
void main() {
  if (section==5) { colour=planet(); return; }
  if (section==4) {
    colour=emission();
    if (fall.x>0.) colour*=mix(1.,smoothstep(-.16,.037,limb.x),fall.z);
    return;
  }
  if (section==3) { colour=menu(ink); return; }
  if (section==0) {
    vec4 plate=texture(ink,uv);
    vec3 base=readStroke(ink)*light;
    // Scroll a seamless strip in arc length, never in screen space. A
    // feature keeps its identity all the way through a bend in the ribbon.
    if (brushReady) {
      float lit=smoothstep(.04,.54,max(base.b,max(base.g,base.r)));
      float m=stream.x*lit*(1.-smoothstep(.42,1.39,abs(lane.y-.19)));
      float w=stream.z*lit*(1.-m);
      vec3 front=paintGas(vec2(lane.x-time*.227+.31,.38+.185*lane.y));
      vec3 thin=paintGas(vec2(lane.x*1.76-time*.294,.68+.218*lane.y));
      vec3 back=paintGas(vec2(lane.z-time*.181,.39+.20*lane.w));
      vec3 shine=theme==0 ? vec3(.16,.96,.78) : theme==1 ? vec3(1.,.51,.21) : vec3(.64,.74,1.);
      vec3 shadow=theme==2 ? vec3(1.09,1.,.41) : vec3(.76,.80,.62);
      float detail=m*(.48*(front.b-.46)+.205*(thin.b-.42))+.67*w*(back.b-.42);
      base=base*(1.+detail*shadow)+shine*(m*(.246*front.r+.11*thin.r)+w*.339*back.r);
      vec3 cloud=paintGas(vec2((uv.x-.25*uv.y)*1.6-time*.049,.55+(uv.y-.60)*.62+uv.x*.2));
      float mist=stream.y*lit*(1.-m);
      base=base*(1.+mist*.34*(cloud.b-.36))+shine*mist*.153*cloud.r;
      if (theme==0) {
        vec2 d=uv*vec2(1672.,941.)-vec2(1240.,55.);
        vec3 jet=paintGas(vec2((d.x-d.y)/714.-time*.312,.4+(d.x+1.08*d.y)/300.));
        base=base*(1.+stream.w*.59*(jet.b-.36))+shine*stream.w*.39*jet.r;
      }
    }
    colour=caustic(vec4(min(vec3(plate.a),base),plate.a));
    if (settle<1.) {
      // The title and home share one surface and one orbit mesh.
      // Keep the feathered margin until the camera covers the window.
      vec2 edge=min(uv,1.-uv);
      vec2 width=vec2(.34,.26)*max(.0001,1.-settle*settle*settle);
      vec2 fade=smoothstep(vec2(0.),width,edge);
      float amount=smoothstep(.03,.94,settle)*fade.x*fade.y;
      float alpha=mix(texture(title,uv).a,1.,amount);
      colour*=alpha;
      if (settle<.32) colour=mix(menu(title),colour,smoothstep(0.,.32,settle));
    }
    return;
  }
  vec4 inkPixel=texture(ink,uv);
  vec3 c=readStroke(ink);
  if (brushReady) {
    // The light follows the ink of the funnel and the long ray beyond
    // the glass. Empty space and the clear aperture receive no particles.
    vec3 current=paintGas(stream.xy);
    float power=section==1 ? stream.z*.23 : stream.z*.12+stream.w*.195;
    c*=1.+power*(current.b-.38);
  }
  colour=vec4(min(vec3(inkPixel.a),c*light),inkPixel.a);
  if (section==1) colour*=stream.w;
}`;
