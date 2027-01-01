// Exercise the actual drawing code at fixed flight times, without launching Java.
// Run with --webgl to include projected wall movement, lighting and live orbits.
const assert = require("node:assert/strict");
const { withRenderer } = require("./render-prism.cjs");

const webgl = process.argv.includes("--webgl");

async function inspect(webgl) {
  const lens = webgl ? prism.createLens() : null;
  let projections = 0, transit = 0, shadows = 0, tunnels = 0;
  if (webgl) {
    if (!lens) throw Error("This check needs WebGL 2");
    // Permit asynchronous shader compilation, but never silently run a
    // requested GPU test on fallback paintings if a projection failed.
    for (let i = 0; i < 150 && !lens.render("C", "sky", 0, 960); i++) {
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    const render = lens.render;
    lens.render = (...args) => {
      const surface = render(...args);
      if (!surface) throw Error("Failed projection of " + args[0] + " " + args[1]);
      if (args[1] === "planet") transit++;
      if (args[5]?.fall) shadows++;
      if (args[5]?.throat) tunnels++;
      projections++;
      return surface;
    };
  }
  const sizes = webgl ? [[640, 400], [784, 336], [480, 360]] : [[432, 270], [560, 240], [360, 270]];
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { alpha: false, willReadFrequently: true });
  const result = [];
  // A fast-moving silhouette travels a measurable distance in 20 µs.
  // Compare the immediate limits at a change of scene separately from
  // the regular motion of the projected surfaces.
  const epsilon = 1e-7;
  function frame(theme, travel, exit = 0, landing = "intro") {
    const { width, height } = canvas;
    const sceneTime = (exit - 1) * prism.approachSeconds;
    prism.drawSky(ctx, width, height, travel, { lens, theme, travel, exit, landing, sceneTime });
    return ctx.getImageData(0, 0, width, height).data;
  }
  function difference(a, b) {
    let sum = 0;
    for (let i = 0; i < a.length; i++) sum += Math.abs(a[i] - b[i]);
    return sum / (a.length * .75);
  }

  // A mathematically continuous projection can still jump in playback.
  // At 60 Hz a frame straddling a seam should be comparable to the ones
  // immediately before and after it. Use the same rule for a fast limb
  // sweeping the screen as for an almost stationary star field.
  function spike(draw, at, step = 1/60) {
    const left = draw(at - .5 * step);
    const right = draw(at + .5 * step);
    const before = difference(draw(at - 1.5 * step), left);
    const after = difference(right, draw(at + 1.5 * step));
    return Math.max(0, difference(left, right) - 1.5 * Math.max(before, after));
  }

  // Probe the visible picture, independent of the chosen renderer. The
  // first plate stays registered while the throat opens inside its shadow.
  function orbit(render) {
    const draw = ctx.drawImage;
    let pose;
    ctx.drawImage = function(image, x, y, w, h, ...rest) {
      if (!rest.length && w === 1672 && h === 941 && y < -360 && y > -440) {
        const { a, b, c, d, e, f } = this.getTransform();
        pose = [a, b, c, d, e, f, x, y];
      }
      return draw.apply(this, arguments);
    };
    try { render(); } finally { ctx.drawImage = draw; }
    if (!pose) throw Error("Missing horizon during flight");
    return pose;
  }

  function checkOrbit(theme) {
    let drift = 0;
    const fixed = (a, b) => {
      for (let i = 0; i < a.length; i++) drift = Math.max(drift, Math.abs(a[i] - b[i]));
    };
    const start = orbit(() => frame(theme, 0));
    for (const t of [.72, 1.18, 1.68, 1.85]) fixed(start, orbit(() => frame(theme, t)));
    const end = orbit(() => frame(theme, 16, 1));
    fixed(end, orbit(() => frame(theme, 16, 1, "menu")));
    for (const u of [.55, .72, .94]) {
      fixed(end, orbit(() => frame(theme, 12 + u * prism.approachSeconds, u)));
    }
    const before = frame(theme, .13);
    const inside = frame(theme, 1.27);
    let change = 0;
    // The energy should move to a new depth around the guide, not be
    // limited to an animated dot or to the outside of the aperture.
    for (let x = 420; x <= 540; x++) for (let y = 185; y < 305; y++) {
      if ((x-480)**2+(y-251)**2 < 225) continue;
      const i = 4*(y*960 + x);
      change += Math.abs(inside[i+1]-before[i+1])+Math.abs(inside[i+2]-before[i+2]);
    }
    if (change < 130000) throw Error("No inner wall in " + theme + " " + change);
    return drift;
  }

  // Count short isolated streaks on the black sky. Glints attached to the
  // prism and long connected regions of painted ink are part of the drawing.
  function streaks(pixels) {
    const { width: w, height: h } = canvas;
    const mask = new Uint8Array(w * h);
    for (let i = 0; i < mask.length; i++) {
      mask[i] = Math.max(pixels[4*i], pixels[4*i+1], pixels[4*i+2]) >= 40;
    }
    function isolated(left, top, right, bottom) {
      // Ignore tiny highlights in a textured planet, cloud or bevel.
      const k = 3;
      for (let y = top - k; y <= bottom + k; y++) {
        for (let x = left - k; x <= right + k; x++) {
          if (x > left - k && x < right + k && y > top - k && y < bottom + k) continue;
          const i = 4 * (y*w + x);
          if (Math.max(pixels[i], pixels[i+1], pixels[i+2]) > 24) return false;
        }
      }
      return true;
    }
    const queue = new Int32Array(w * h);
    let count = 0;
    for (let first = 0; first < mask.length; first++) {
      if (!mask[first]) continue;
      mask[first] = 0;
      let left = w, right = 0, top = h, bottom = 0, size = 1;
      queue[0] = first;
      for (let i = 0; i < size; i++) {
        const pos = queue[i], x = pos % w, y = Math.floor(pos / w);
        left = Math.min(left, x); right = Math.max(right, x);
        top = Math.min(top, y); bottom = Math.max(bottom, y);
        for (let row = Math.max(y - 1, 0); row <= Math.min(y + 1, h - 1); row++) {
          for (let col = Math.max(x - 1, 0); col <= Math.min(x + 1, w - 1); col++) {
            const index = row * w + col;
            if (mask[index]) {
              mask[index] = 0;
              queue[size++] = index;
            }
          }
        }
      }
      const span = Math.max(right - left, bottom - top);
      if (span >= 2 && span <= 22 && size <= 2 * span + 3 && left > .28*w && right < .72*w &&
          top > .17*h && bottom < .72*h && isolated(left, top, right, bottom)) count++;
    }
    return count;
  }

  for (const theme of ["A", "B", "C"]) {
    projections = transit = shadows = tunnels = 0;
    lens?.render(theme, "sky", 0, 960);
    canvas.width = 960;
    canvas.height = 600;
    const drift = checkOrbit(theme);
    // The tunnel flips every 24 s. Four passes exercise every planet
    // variant both in the glass and in the space beyond it.
    const probes = [3.51, 4.12, 4.6, 5.34, 5.72, 7.6, 9.16];
    const passes = [0, 24, 48, 72];
    const loose = passes.flatMap(start => probes.map(offset => start + offset))
      .map(t => ({ at: t, count: streaks(frame(theme, t)) }))
      .filter(sample => sample.count);
    let max = -1, worst, checks = 0, returnGap = 0, cut = 0, cutAt;
    // Check both the moment of totality and the final limb. At the
    // first boundary only the planet may be visible, at the second it
    // must be completely outside the picture, even on an ultrawide.
    let covered = 0, total = 0, totalAt, excess = 0, spikeAt;
    function observe(draw, at, where, step) {
      const n = spike(draw, at, step);
      if (n > excess) { excess = n; spikeAt = { ...where, at }; }
    }
    for (const [w, h] of sizes) {
      canvas.width = w;
      canvas.height = h;
      // Test both orientations of the glass, including when the sky
      // behind the bevel stops drawing and when the two facets agree.
      const depths = [0, .187, .42, .62, .771, .871, .94, 1];
      const gates = [20.95, 44.95].flatMap(start =>
        depths.map(d => start + 4.7 * d).concat(start + 10.1));
      for (const t of [.24, .69, 1.21, 1.65, 2.02, 2.62, prism.enterSeconds, 7.05, ...gates]) {
        const change = difference(frame(theme, t - epsilon), frame(theme, t + epsilon));
        if (change > cut) { cut = change; cutAt = { w, h, t }; }
        observe(x => frame(theme, x), t, { w, h });
      }
      for (const landing of ["intro", "menu", "panorama"]) {
        // The last surface of the transit and the two ends of the
        // change in bearing match the actual launcher and title views.
        const back = (rejoin, travel = null, exit = 0) => {
          prism.drawSky(ctx, w, h, 2, { lens, theme, travel, exit, landing, rejoin });
          return ctx.getImageData(0, 0, w, h).data;
        };
        returnGap = Math.max(returnGap,
          difference(back(undefined, 20, 1), back(0)),
          difference(back(0), back(.00001)),
          ...[.32,.37,.69,.82,.959,.999].map(u => {
            const t = .5 - Math.sin(Math.asin(1-2*u)/3);
            observe(x => back(x), t, { w, h, landing, back: true }, 1/(60*1.14));
            return difference(back(t-epsilon),back(t+epsilon));
          }),
          difference(back(.99999), back(undefined)));
        // The release can arrive while inside the first aperture.
        // Test an uninterrupted camera path across that boundary.
        for (const departure of [1.32, 1.59, 1.61, 2.15, 2.45]) {
          const early = t => frame(theme, t, (t - departure) / prism.approachSeconds, landing);
          const change = difference(early(prism.enterSeconds - epsilon), early(prism.enterSeconds + epsilon));
          if (change > cut) { cut = change; cutAt = { w, h, departure, landing }; }
        }
        const mid = prism.foregroundEnd / 2;
        const reference = frame(theme, 1.31, mid - epsilon, landing);
        for (const departure of [.91, 4.7, 11.6, 22.94]) {
          const draw = t => frame(theme, departure + t * prism.approachSeconds, Math.max(0, t), landing);
          for (const at of [0, mid, prism.foregroundEnd]) {
            observe(draw, at, { w, h, landing, departure }, 1/(60*prism.approachSeconds));
          }
        }
        for (const departure of [
          0, .5, 1.4, 2.4, 3.8, 5.5, 6.53, 7.2, 12.12, 16, 20.72, 21.54,
          22.4, 22.94, 23.12, 23.82, 24.26, 24.84, 25.24, 25.32, 25.55, 29.3, 60, 182.5,
        ]) {
          const sample = t => frame(theme, departure + t * prism.approachSeconds, t, landing);
          const near = sample(mid - epsilon);
          const far = sample(mid + epsilon);
          const step = difference(near, far);
          covered = Math.max(covered, difference(reference, near));
          if (step > total) { total = step; totalAt = { w, h, landing, departure }; }
          const change = difference(sample(prism.foregroundEnd - .00001), sample(prism.foregroundEnd + .00001));
          if (change > max) { max = change; worst = { w, h, landing, departure }; }
          checks++;
        }
      }
    }
    result.push({ theme, projections, transit, shadows, tunnels, covered, total, totalAt, drift, probes: probes.length * passes.length, loose, cut, cutAt, excess, spikeAt, checks, max, returnGap, worst });
  }
  lens?.dispose();
  return result;
}

withRenderer(page => page.evaluate(inspect, webgl), { webgl }).then(results => {
  for (const row of results) console.log(JSON.stringify(row));
  for (const row of results) {
    assert.equal(row.checks, 216);
    if (webgl) assert.ok(row.projections >= row.probes + row.checks, "Missing projections in " + row.theme);
    if (webgl) assert.ok(row.transit >= row.checks && row.shadows >= 4 && row.tunnels >= 4, "Missing geometry in " + row.theme);
    assert.ok(row.covered < .001, "Uncovered scene at eclipse in " + row.theme);
    assert.ok(row.total < .02, "Visible cut at eclipse in " + row.theme);
    assert.ok(row.drift < .00001, "Unwanted camera movement in " + row.theme);
    assert.equal(row.probes, 28);
    assert.deepEqual(row.loose, [], "Detached streaks in " + row.theme);
    assert.ok(row.cut < .02, "Visible cut during a long flight in " + row.theme);
    assert.ok(row.returnGap < .02, "Scene changed on return for " + row.theme);
    assert.ok(row.excess < .4, "A jump in playback for " + row.theme);
    assert.ok(row.max < .2, "Uncovered frame at the handoff for " + row.theme);
  }
}).catch(e => { console.error(e); process.exitCode = 1; });
