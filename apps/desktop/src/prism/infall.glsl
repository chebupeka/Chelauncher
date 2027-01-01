// The camera passes the shadow. R is the current apparent radius in plate
// pixels. For a point at angular separation u the outer image solves
// b - E² / b = u. Choose E so the original silhouette projects to R.
// The near side of the tilted disk is in front of the critical curve.
uniform vec4 fall; // R, inclination, opening, bank
out vec3 limb;
void infall() {
  limb=vec3(0.);
  if (fall.x <= 0.) return;
  vec2 v=(gl_Position.xy/gl_Position.w*vec2(.5,-.5)+.5)*size-core.xy;
  float r=max(length(v),.01);
  vec2 n=v/r;
  float front=smoothstep(.03,.94,n.y-n.x*(theme==0 ? .31 : -.068));
  float nearEdge=theme==0 ? .47 : theme==1 ? .57 : .49;
  float edge=core.z*(1.-nearEdge*front*fall.y);
  float e2=fall.x*max(0.,fall.x-edge);
  float b=.5*(r+sqrt(r*r+4.*e2));
  float altitude=(r-edge)/core.z;
  // Rays with smaller impact distances turn through a larger angle.
  // Keep the outside of the frame on the original camera heading.
  float proximity=fall.x/max(fall.x,b);
  float turn=-fall.w*proximity*proximity;
  vec2 ray=mat2(cos(turn),sin(turn),-sin(turn),cos(turn))*n;
  // The straight part at the origin is invisible once the aperture opens.
  // It avoids a degenerate pole on the two triangles crossing the axis.
  vec2 q=ray*mix(r,b,smoothstep(.035,.31,r/core.z));
  limb=vec3(altitude,n);
  gl_Position.xy=((q+core.xy)/size-.5)*vec2(2.,-2.)*gl_Position.w;
}
