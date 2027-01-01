uniform sampler2D matter;
uniform float massTime;
in vec4 lane;

vec3 paintGas(vec2 q) {
  // Lay the last 16% of one brush sheet under the first 16% of the
  // next in material space. Both samples have exactly the same velocity.
  // Position, tangent and filter footprint agree across the tile join.
  vec2 stepX=dFdx(q)*vec2(.84,1.);
  vec2 stepY=dFdy(q)*vec2(.84,1.);
  vec2 p=vec2(fract(q.x)*.84,q.y);
  vec3 colour=textureGrad(matter,p,stepX,stepY).rgb;
  if (p.x>=.16) return colour;
  vec3 tail=textureGrad(matter,p+vec2(.84,0.),stepX,stepY).rgb;
  return mix(tail,colour,smoothstep(0.,.16,p.x));
}

// Both the splash cutout and the full-bleed view have the same optical
// origin. v is relative to that centre in units of a 1004px-wide drawing.
vec3 stampFlow(vec3 base, vec2 v, float seconds) {
  float x=v.x;
  float edge=theme==0 ? 23.+.296*x :
             theme==1 ? 54.-.148*x-.0003*x*x :
             63.+.215*x-35.*sin(x*.009);
  float across=(v.y-edge)/(25.+.095*abs(x));
  float along=x*(1.+.0000019*x*x)/540.;
  vec3 front=paintGas(vec2(along-seconds*.227+.31,.38+.185*across));
  // Unwrap the returning arm from the far right to the upper left.
  vec2 farSide=theme==2 ? v-vec2(57.,-17.) : v;
  float roll=theme==0 ? .31 : theme==1 ? -.145 : -.295;
  farSide.y=(farSide.y-roll*farSide.x)/(theme==1 ? .86 : .36);
  float radius=length(farSide);
  float azimuth=atan(-farSide.y,farSide.x+.001);
  float reach=theme==0 ? 288. : theme==1 ? 138. : 257.;
  vec3 rear=paintGas(vec2(azimuth*.51-seconds*.181,.39+.0031*(radius-reach)));
  float lit=smoothstep(.04,.54,max(base.b,max(base.g,base.r)));
  float lip=(1.-smoothstep(.42,1.39,abs(across-.19)))*lit;
  float top=smoothstep(.02,.46,azimuth)*(1.-smoothstep(2.48,3.12,azimuth));
  top*=lit*(1.-lip)*(1.-smoothstep(.26,.64,abs(radius/reach-1.)));
  vec3 shine=theme==0 ? vec3(.16,.96,.78) : theme==1 ? vec3(1.,.51,.21) : vec3(.64,.74,1.);
  vec3 shadow=theme==2 ? vec3(1.09,1.,.41) : vec3(.76,.80,.62);
  float detail=lip*.58*(front.b-.46)+top*.57*(rear.b-.42);
  return base*(1.+detail*shadow)+shine*(lip*.28*front.r+top*.3*rear.r);
}

vec4 emission() {
  float belt=lane.z, second=lane.w;
  float y=prism.y;
  float x=prism.x;
  float g=lane.y;
  float nearSide=smoothstep(.04,.67,light.x);
  // Each streamline advances continuously at its own orbital speed.
  // Only the sample coordinate wraps. No exposure or position is reset.
  float row=y*.226+.273*mod(belt,3.)+.021;
  vec3 pigment=paintGas(vec2(x,row));
  float edge=smoothstep(0.,.14,min(y,1.-y));
  float inkLevel=max(pigment.r,max(pigment.b,pigment.g));
  float hot=smoothstep(.12,.98,dot(pigment,vec3(.3,.51,.19)));
  vec3 under=texture(ink,uv).rgb;
  float mask=smoothstep(.02,.33,max(under.r,max(under.b,under.g)));
  float brightSide=smoothstep(.45,1.26,g);
  float strength=.87/(1.+belt*.54);
  float rim=length(light.yz);
  // Keep the new strokes on the silhouette of each illustration. Far
  // light never fills in the shadow. Foreground material may cross it.
  float envelope=theme==0 ? 1.-smoothstep(2.5,4.52,rim) : 1.-smoothstep(1.34,1.98,rim);
  float nearLight=smoothstep(.15,.96,nearSide)*(1.-second);
  float field=mix(.017,1.,mask);
  strength*=field*envelope;
  if (theme==0) strength*=1.-.86*nearLight*(1.-smoothstep(.65,1.65,rim));
  strength*=mix(smoothstep(1.,1.08,rim),1.,nearSide*(1.-second));

  if (theme==0) strength*=.67;
  if (second>.5) strength*=.48;
  float beam=clamp(.24+.78*g*g*g,.25,1.53);
  vec3 shade=mix(vec3(.24,.24,.82),vec3(.54,.65,1.),brightSide);
  vec3 paper=mix(vec3(.84,.72,1.),vec3(.79,1.,1.),brightSide);
  if(theme==0) {
    shade=mix(vec3(.28,.11,.69),vec3(.04,.8,.83),brightSide);
    paper=mix(vec3(.53,.98,.79),vec3(.94,1.,.83),brightSide);
  } else if (theme==1) {
    shade=mix(vec3(.86,.06,.36),vec3(.54,.25,.94),brightSide);
    paper=mix(vec3(1.,.48,.21),vec3(1.,.92,.58),brightSide);
  }
  vec3 colour=mix(shade,paper,hot);
  if(theme==2) colour=mix(colour,pigment/max(inkLevel,.01),.31);
  float alpha=clamp(edge*strength*inkLevel*(.56+.64*beam),0.,.91);
  return vec4(min(vec3(1.),colour*(.75+.48*beam))*alpha,alpha);
}
