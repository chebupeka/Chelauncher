// Measure the painted currents in the built launcher on a fixed clock.
// Sampling along their curves separates the direction of the gas from the
// stationary colour of the underlying illustration and the shape of the rim.
const assert = require("node:assert/strict");
const { chromium } = require("playwright");
const { mockLauncher } = require("./check-launcher-ui.cjs");
const { serveDist } = require("./check-mods-ui.cjs");

function clock() {
  let ticket = 0;
  const queue = new Map();
  window.requestAnimationFrame = fn => { queue.set(++ticket, fn); return ticket; };
  window.cancelAnimationFrame = id => queue.delete(id);
  window.tick = now => {
    for (const id of [...queue.keys()]) {
      const fn = queue.get(id);
      queue.delete(id);
      if (fn) fn(now);
    }
  };
  const prototype = WebGL2RenderingContext.prototype;
  const draw = prototype.drawElements;
  window.draws = 0;
  prototype.drawElements = function (...args) {
    window.draws++;
    return draw.apply(this, args);
  };
}

function measure() {
  // 640 x 400 reference projection. The first path goes through the
  // near side. The second cuts across the bright top curl, right to left.
  const source = document.querySelector(".prism-sky");
  const width = 640, height = 400;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", {willReadFrequently: true});
  const paths = [
    { name:"near", direction:1, knots:[[42,119],[80,139],[137,159],[184,173],[221,184]] },
    { name:"far", direction:-1, knots:[[318,76],[355,64],[395,54],[432,50],[458,54]] },
  ];
  for (const path of paths) {
    const { knots } = path;
    path.frames = [];
    path.strip = [];
    for (let i=1;i<knots.length;i++) {
      const [x0,y0] = knots[i-1], [x1,y1] = knots[i];
      for (let x=x0;x<x1;x++) {
        const y = y0+(y1-y0)*(x-x0)/(x1-x0);
        path.strip.push([4*(width*Math.floor(y)+x),y-Math.floor(y)]);
      }
    }
  }
  let lightInShadow = 0;
  function luma(pixels, i) {
    return .21*pixels[i] + .72*pixels[i+1] + .07*pixels[i+2];
  }
  for (let i=0;i<180;i++) {
    window.tick(2000+i*1000/30);
    context.drawImage(source,0,0,width,height);
    const pixels = context.getImageData(0,0,width,height).data;
    lightInShadow = Math.max(lightInShadow,luma(pixels,4*(width*167+320)));
    for (const path of paths) {
      const row = new Float32Array(path.strip.length*19);
      let next = 0;
      for (let n=-9;n<=9;n++) {
        for (const [pos,ratio] of path.strip) {
          const j = pos+n*width*4;
          row[next++] = (1-ratio)*luma(pixels,j)+ratio*luma(pixels,j+width*4);
        }
      }
      path.frames.push(row);
    }
  }

  return { lightInShadow, paths:paths.map(({name,direction,frames,strip}) => {
    // Remove the static drawing. Fit the time derivative against the
    // tangent derivative over each strip, across consecutive frames.
    const mean = new Float32Array(frames[0].length);
    for (const frame of frames) for (let i=0;i<frame.length;i++) mean[i]+=frame[i]/frames.length;
    const velocity = [];
    let minDifference = Infinity;
    for (let t=1;t<frames.length-1;t++) {
      let speed = 0, power = 0, difference = 0;
      for (let i=0;i<mean.length;i++) {
        const x = i%strip.length;
        if (x<2 || x>=strip.length-2) continue;
        const dx = (frames[t][i+2]-mean[i+2]-frames[t][i-2]+mean[i-2])*.25;
        const dt = (frames[t+1][i]-frames[t-1][i])*.5;
        power += dx*dx;
        speed -= dx*dt;
        difference += Math.abs(frames[t][i]-frames[t-1][i]);
      }
      velocity.push(30*speed/Math.max(.001,power));
      minDifference = Math.min(minDifference,difference/mean.length);
    }
    const reverse = velocity.filter(v=>v*direction<=0).length;
    velocity.sort((a,b)=>a-b);
    return { name, reverse, minDifference, median:velocity[Math.floor(velocity.length/2)] };
  }) };
}

async function main() {
  const {server} = await serveDist("prism");
  const browser = await chromium.launch({channel:process.env.CHELAUNCHER_TEST_BROWSER || "msedge"});
  try {
    const page = await browser.newPage({viewport:{width:960,height:600}, reducedMotion:"no-preference"});
    const errors = [];
    page.on("pageerror", e=>errors.push(e.message));
    await page.addInitScript(mockLauncher, {generator:true,prism:true});
    await page.addInitScript(clock);
    await page.goto("http://127.0.0.1:"+server.address().port);
    // Initial decode and asynchronous GL linking run on the real device.
    for (let i=0;i<100;i++) {
      const ready = await page.evaluate(i => {
        window.tick(i*17);
        return window.draws>=8 && document.querySelector(".prism-sky")?.dataset.theme==="C";
      },i);
      if (ready) break;
      await page.waitForTimeout(120);
    }
    assert.ok(await page.evaluate(()=>window.draws>=8), "This check needs WebGL 2");
    const result = await page.evaluate(measure);
    assert.deepEqual(errors,[]);
    console.table(result.paths);
    assert.ok(result.lightInShadow<8, "Centre should stay black");
    for (const lane of result.paths) {
      assert.equal(lane.reverse,0,lane.name+" current changed direction");
      assert.ok(lane.minDifference>.12,lane.name+" current stopped");
      assert.ok(Math.abs(lane.median)>10,lane.name+" current is barely moving");
    }
  } finally {
    await browser.close();
    server.close();
  }
}
main().catch(error=>{ console.error(error); process.exitCode = 1; });
