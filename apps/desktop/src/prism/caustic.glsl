uniform vec4 fall;
in vec3 limb;

// The first image of the guide meets the receding limb. Refraction
// separates red and blue on opposite sides of its narrow white caustic.
vec4 caustic(vec4 sky) {
  if (fall.x<=0.) return sky;
  float q=limb.x;
  float a=mix(1.,smoothstep(-.16,.037,q),fall.z);
  float gain=fall.z*(.44+.56*fall.y);
  float offset=q+.019;
  vec3 d=vec3(offset)+vec3(.064,0.,-.086);
  vec3 rim=exp(-425.*d*d)+.315*exp(-42.*d*d);
  float angle=.7-.28*limb.y+.10*limb.z;
  vec3 tint=theme==0 ? vec3(.34,1.,.89) : theme==1 ? vec3(1.,.67,.29) : vec3(.66,.79,1.);
  vec3 energy=gain*angle*(rim*.95+tint*.46*exp(-11.*q*q));
  return vec4(min(vec3(1.),sky.rgb+energy),1.)*a;
}
