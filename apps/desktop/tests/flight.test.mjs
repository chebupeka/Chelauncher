import test from "node:test";
import assert from "node:assert/strict";
import { Arrival, FlightDetail, MotionClock, cameraStep, approachSeconds } from "../src/prism/flightClock.ts";
import { TraceClock, trailPhase } from "../src/prism/flightTrace.ts";

test("only sustained slow foreground frames change the flight resolution", () => {
  const detail = new FlightDetail();
  for (let i=0;i<80;i++) {
    assert.equal(detail.update(100,true,false),false);
    assert.equal(detail.update(16,true,true),false);
  }
  assert.equal(detail.update(400,true,true),false);
  assert.equal(detail.scale,1);
  for (let i=0;i<65;i++) detail.update(33,true,true);
  assert.equal(detail.scale,.6);
  assert.ok(detail.update(16,false,true));
  assert.equal(detail.scale,1);
});

test("a slow home screen can pick a smaller surface, but the shot holds it through return", () => {
  const detail = new FlightDetail();
  for (let i=0;i<14;i++) detail.update(33,true,true);
  assert.equal(detail.scale,.83);
  for (const interval of [16,33,66,100]) {
    for (let i=0;i<600;i++) assert.equal(detail.update(interval,true,true,true),false);
  }
  assert.equal(detail.scale,.83);
  for (let i=0;i<499;i++) detail.update(16,true,true);
  assert.equal(detail.scale,.83);
  assert.equal(detail.update(16,true,true),true);
  assert.equal(detail.scale,1);
});

test("a steady 50 Hz cadence does not alternate between lower and higher resolution", () => {
  const detail = new FlightDetail();
  for (let i=0;i<1800;i++) {
    const before = detail.scale;
    detail.update(20,true,true);
    assert.ok(detail.scale<=before);
  }
  assert.ok(detail.scale>=.6);
});

test("a late launch or a background tab cannot queue an in-flight resize", () => {
  const detail = new FlightDetail();
  for (const focused of [true,false]) {
    for (let i=0;i<13;i++) detail.update(33,true,true);
    for (let i=0;i<180;i++) assert.equal(detail.update(42,true,focused,true),false);
    assert.equal(detail.update(33,true,true),false);
    assert.equal(detail.scale,1);
    detail.update(16,false,true);
  }
});

test("the camera survives late frames without speeding through the gate", () => {
  assert.equal(cameraStep(-4,true),0);
  assert.equal(cameraStep(1000/60,true),1/60);
  assert.equal(cameraStep(1000/30,true),1/30);
  assert.equal(cameraStep(420,true),.064);
  assert.equal(cameraStep(100,false),.1);
  assert.equal(cameraStep(30000,false),.15);
});

test("a single missed frame cannot throw the disk forward, slower panels still advance in real time", () => {
  const clock=new MotionClock();
  for(let i=0;i<60;i++) assert.equal(clock.step(1000/60,true),1/60);
  const late=clock.step(130,true);
  assert.ok(late>1/60 && late<1/50);
  assert.ok(clock.step(1000/60,true)<late);
  for(let i=0;i<60;i++) clock.step(1000/30,true);
  assert.ok(Math.abs(clock.step(1000/30,true)-1/30)<1e-6);
  assert.equal(clock.step(120,false),.12);
  assert.equal(clock.step(1000/90,true),1/90);
});

test("elapsed time alone never finishes a flight, even on a large modpack", () => {
  const a = new Arrival();
  for (const t of [0,24000,245000,299000]) {
    assert.deepEqual(a.sample(t,false,false,false),{exit:0,passing:false});
  }
});

test("the approach uses visual time and resumes its status if graphics stalls", () => {
  const a = new Arrival();
  assert.equal(a.sample(0,true,false,false).exit,0);
  assert.equal(a.sample(470,true,false,false).exit,.064/approachSeconds);
  for (let i=1;i<=86;i++) a.sample(470+i*20,true,false,false);
  assert.deepEqual(a.sample(2200,true,false,false),{exit:1,passing:true});
  assert.deepEqual(a.sample(2500,true,false,false),{exit:1,passing:false});
  assert.deepEqual(a.sample(4310,true,false,false),{exit:1,passing:false});
  assert.deepEqual(a.sample(9000,true,true,false),{exit:1,passing:true});
});

test("a lost window cannot reverse the view before a silent client creates a second one", () => {
  const a = new Arrival();
  let end = 0;
  for(let time=0;time<=5000;time+=20) {
    const visible=time<140 || time>=4400;
    const frame=a.sample(time,false,visible,false,4+time/1000);
    assert.equal(a.departure,4);
    assert.ok(frame.exit>=end && frame.exit<=1);
    end=frame.exit;
    if (time>=2500) {
      assert.equal(frame.exit,1);
      assert.equal(frame.passing,visible);
    }
  }
});

test("reduced motion waits for visibility and skips the animation", () => {
  const a = new Arrival();
  a.sample(0,true,false,true);
  assert.equal(a.sample(1000,true,false,true).exit,0);
  assert.equal(a.sample(1001,true,true,true).exit,1);
  assert.equal(a.sample(1002,true,false,true).exit,0);
});


test("file progress eases up to its target and moving reflections wrap outside the rail", () => {
  const clock=new TraceClock();
  clock.update(0,"files",0,false);
  for (let i=1;i<=360;i++) {
    const previous=clock.value;
    const target=Math.min(1,Math.ceil(i/32)/9);
    clock.update(i*16,"files",target,false);
    assert.ok(clock.value>=previous && clock.value<=target);
    for (const index of [0,1]) {
      const prev=trailPhase((i-1)*.016,index), next=trailPhase(i*.016,index);
      assert.ok(next>prev || (prev>1.45 && next<0));
    }
  }
  assert.ok(clock.value>.999);
  clock.update(5800,"loading",null,true);
  assert.equal(clock.known,0);
  clock.update(6000,"new",.2,true);
  assert.equal(clock.value,.2);
  assert.equal(clock.known,1);
});
