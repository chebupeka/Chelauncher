import emission from "./emission.glsl?raw";

// The second draw is a disk in Schwarzschild projection. Its material is a
// separate illustrated plate, sampled in the local coordinates of the gas.
export const gasVertex = `
// pos is the bent image in shadow radii, trace.xy the emission angle
// and cross-stream position. Spin and ray delay come from the orbit mesh.
layout(location=3) in vec2 layer;
uniform float massTime;
out vec4 lane;
out vec4 stream;
void gasVertex() {
  float nearEdge = smoothstep(.15,.83,star.z)*(1.-layer.y);
  vec2 projected = core.xy + pos*core.z + nearEdge*eye*vec2(.17,.5);
  stream=vec4(0.);
  gl_Position = vec4((projected/size-.5)*vec2(2.,-2.),0.,1.);
  uv = projected/size;
  prism = vec2(trace.x+trace.z*massTime,trace.y);
  lane = vec4(star.x,star.y,layer);
  light = vec3(star.z,pos);
}
`;
export const gasFragment = "in vec4 stream;\n" + emission;
