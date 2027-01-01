// Camera-space sphere. Every fragment casts a ray through the camera
// plane. During the occultation the illuminated edge sweeps over the
// vanishing point. The opposite hemisphere catches light from the disk.
uniform vec2 eye;
uniform vec4 transit;    // direction of travel, signed distance, depth
uniform vec4 sunlight;   // two directions on the view plane
uniform float drive;

vec4 planet() {
  vec2 p=(uv*2.-1.)*eye;
  float focus=drive;
  vec3 ray=normalize(vec3(p,focus));
  vec3 c=vec3(transit.xy*transit.z,transit.w);
  float t=time;
  float along=dot(ray,c);
  vec3 impact=along*ray-c;
  float miss=length(impact);
  float shell=1.-miss;
  float aa=clamp(fwidth(shell),.0005,.024);
  if (along<0. || shell<-.19) return vec4(0.);
  float entry=sqrt(max(0.,1.-miss*miss));
  vec3 n=normalize(impact-ray*entry);
  vec3 sun=normalize(vec3(sunlight.xy,focus));
  vec3 disk=normalize(vec3(sunlight.zw,focus));
  float dawn=dot(n,sun);
  float dusk=dot(n,disk);
  // Orthographic chart of the painted cloud belts. The axis turns
  // with the globe, so the storm at the equator remains fixed to it.
  float a=-.42+.37*t;
  float b=.47*(t-.46);
  vec3 u=vec3(cos(a),sin(a),0.);
  vec3 v=vec3(-sin(a),cos(a),0.);
  vec3 m=vec3(dot(n,u),dot(n,v),n.z);
  m.xz=mat2(cos(b),sin(b),-sin(b),cos(b))*m.xz;
  vec2 at=m.xy;
  vec2 st=vec2(.491,.497)+vec2(.488,.490)*at;
  vec3 wind=texture(ink,vec2(.06,.04)+vec2(.73,.44)*vec2(st.x,.36+st.y)+.015*t).rgb;
  vec2 skyAxis=vec2(-transit.y,transit.x);
  float arc=dot(impact.xy,skyAxis);
  vec3 wisps=paintGas(vec2(.81*arc+t*.22,.41+.08*arc+shell*1.06));
  float airCloud=wisps.b*.76+wisps.r*.32;
  vec3 paint=texture(ink,st).rgb;
  vec3 noon=vec3(1.,.51,.21);
  vec3 night=vec3(.29,.43,1.);
  vec3 shade=vec3(.19,.084,.257);
  if (theme==0) {
    noon=vec3(.37,1.,.74);
    night=vec3(.36,.14,1.);
    shade=vec3(.06,.21,.33);
    paint=paint.brg*vec3(.64,1.,1.);
  } else if (theme==1) {
    noon=vec3(1.,.89,.44);
    night=vec3(1.,.18,.43);
    shade=vec3(.31,.077,.3);
    paint=vec3(paint.r,paint.g*.71,paint.g*.61+paint.b*.63);
  }
  float warm=1.-smoothstep(.34,.623,t);
  float cool=smoothstep(.293,.658,t);
  float key=smoothstep(-.69,.55,dawn)*warm;
  float other=smoothstep(-.64,.35,dusk)*cool;
  float depth=1.-smoothstep(.0,.52,shell);
  float light=dot(paint,vec3(.51,.32,.17));
  vec3 body=vec3(.016,.01,.036)+paint*vec3(.194,.127,.218)+shade*light+wind.b*vec3(.032,.039,.127);
  body+=key*(paint*1.04+noon*.11)+night*light*other*1.12;
  vec3 line=mix(noon,night,smoothstep(.31,.71,t));
  float scattering=clamp(1.-smoothstep(.0,.31,abs(shell)),0.,1.);
  vec3 haze=line*(.20+1.31*key+.93*other);
  float band=airCloud*(1.-smoothstep(.03,.46,shell));
  vec3 violet=theme==0 ? vec3(.03,.42,.49) : theme==1 ? vec3(1.,.04,.22) : mix(vec3(.94,.24,.093),vec3(.33,.145,.87),cool);
  float veil=(.18+.79*band)*depth;
  body+=haze*(.61*veil+.22*scattering*scattering)+violet*veil*.47;
  body+=.24*band*band*mix(noon,night,t);
  float edge=1.-smoothstep(.0001,.004+aa,abs(shell));
  float prismEdge=1.-smoothstep(.001,.011+aa,abs(shell-.015-.055*airCloud));
  body+=mix(line,vec3(1.),.89)*edge*(.57+airCloud)+line*prismEdge*.42;
  float coverage=smoothstep(-aa,aa,shell);
  float air=exp(-max(0.,-shell)*30.)*(1.-smoothstep(.102,.19,-shell));
  float atmosphere=air*(.45+.32*key+.22*other);
  float alpha=mix(atmosphere,1.,coverage);
  vec3 colour=mix(air*haze*.54+edge*line,body,coverage);
  float eclipseLight=.073/(.055+length(p-sunlight.xy));
  float hotSpot=warm*(.36+.96*airCloud)*exp(-11.*abs(shell))*eclipseLight*
                smoothstep(-.125,-.04,shell);
  vec3 halo=mix(noon,vec3(1.,.98,.83),.2)*hotSpot;
  colour+=halo;
  alpha=min(1.,alpha+hotSpot);
  return vec4(min(vec3(alpha),colour),alpha);
}
