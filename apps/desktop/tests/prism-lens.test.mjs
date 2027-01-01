import test from "node:test";
import assert from "node:assert/strict";
import { frequency, circularOrbit, shadow, lightCone } from "../src/prism/schwarzschild.ts";
import { diskMesh, floats, orbitPath, samplePath } from "../src/prism/disk.ts";
import { Arrival, approachSeconds, dueFrame } from "../src/prism/flightClock.ts";

const tau=2*Math.PI;
const close=(a,b,tolerance)=>assert.ok(Math.abs(a-b)<tolerance, a+" vs "+b);

test("a tangential ray reaches the Schwarzschild turning point", () => {
  for (const radius of [6, 9, 15, 30]) {
    const ray=lightCone(radius);
    close(ray(0).impact,0,1e-10);
    const tangent=Math.max(...Array.from({length:321},(_,i)=>ray(i/320*tau).impact));
    close(tangent,radius/Math.sqrt(1-2/radius),.003);
    assert.ok(ray(tau).impact > shadow);
    assert.ok(ray(tau).impact < ray(.75*tau).impact);
    // Fermat delay gradient is the impact parameter of the same ray.
    const delta=1e-3;
    close((ray(Math.PI+delta).delay-ray(Math.PI-delta).delay)/(2*delta),ray(Math.PI).impact,.002);
  }
});

test("occlusion, beaming and retarded second image refer to the same material", () => {
  const see=circularOrbit(7,.47);
  const front=see(tau/4), far=see(3*tau/4);
  assert.ok(front.y>0 && front.y<shadow);
  assert.ok(far.y< -shadow);
  assert.ok(see(Math.PI).shift > 1 && see(0).shift < 1);
  const overhead=circularOrbit(7,1);
  close(overhead(0).shift,overhead(Math.PI).shift,1e-9);
  for (let i=0;i<64;i++) {
    const a=see(i*tau/64), b=see(i*tau/64,true);
    assert.ok(a.x*b.x+a.y*b.y<0);
    assert.ok(a.delay<b.delay);
    assert.ok(Math.hypot(b.x,b.y)>shadow);
  }
});

test("inner gas laps outer gas and the projected path closes continuously", () => {
  close(frequency(6)/frequency(24),8,1e-8);
  const point=new Float32Array(3);
  for(const id of ["A","B","C"]) {
    for(const echo of [false,true]) {
      const { track }=orbitPath(id,7,echo);
      samplePath(track,-.00001,point);
      const old=point.slice();
      samplePath(track,.00001,point);
      assert.ok(Math.hypot(old[0]-point[0],old[1]-point[1])<.001);
    }
    const {pts,faces}=diskMesh(id);
    assert.ok(pts.every(Number.isFinite));
    assert.ok(faces.every(i=>i<pts.length/floats));
    assert.ok(pts.length/floats<65536);
  }
});

test("moving ink keeps the same cadence after long idle and on high-refresh screens", () => {
  for (const [hz,skip] of [[60,1],[75,1],[90,1],[120,2],[144,2],[165,2],[240,3]]) {
    let last=0;
    for (let i=1;i<=hz*29;i++) {
      const ms=Math.round(10000*i/hz)/10;
      const draw=dueFrame(ms-last,true);
      assert.equal(draw, i%skip===0, hz+" Hz at "+ms);
      if (draw) last=ms;
    }
  }
  assert.equal(dueFrame(16,false),false);
  assert.equal(dueFrame(32,false),true);
});

test("the menu approaches the same material phase even after a delayed launch", () => {
  for (const delay of [0,12_345,37_000]) {
    const a=new Arrival();
    a.sample(0,false,false,false);
    a.sample(delay,true,false,false);
    const shots=Math.round(approachSeconds/.02);
    for(let i=1;i<=shots;i++) a.sample(delay+20*i,true,false,false);
    close(a.sceneTime,0,.001);
    for(let i=shots+1;i<210;i++) {
      const previous=a.sceneTime;
      const frame=a.sample(delay+20*i,true,false,false);
      if (frame.exit>0) assert.ok(a.sceneTime>previous);
    }
  }
});
