import { clamp } from "./cel.ts";

// Stay on one refresh grid. For 120/144/165 Hz panels use every second
// refresh, for 240 Hz every third. A moving 60 Hz target would alternate
// between two and three refreshes at 144 Hz, even on an otherwise idle GPU.
export function dueFrame(elapsed: number, foreground: boolean) {
  return elapsed >= (foreground ? 10.6 : 31);
}

// The visual clock is independent from reported seconds. A slow compositor
// may drop frames when a new texture is uploaded. Do not skip the whole
// entrance or gate to catch up with it. IPC readiness always takes priority.
export function cameraStep(deltaMs: number, foreground: boolean) {
  return Math.min(Math.max(0, deltaMs), foreground ? 64 : 150) / 1000;
}

// A texture upload can take several refreshes. Do not spend the entire
// gap on one step through the glass. Adapt to a sustained rate change
// while limiting the acceleration caused by a single late frame.
export class MotionClock {
  private interval=0;
  step(deltaMs: number, foreground: boolean) {
    const dt=cameraStep(deltaMs,foreground);
    if (!foreground || !dt) {
      this.interval=0;
      return dt;
    }
    if (!this.interval) this.interval=Math.min(dt,1/30);
    this.interval+=.2*(Math.min(dt,this.interval*1.6)-this.interval);
    return this.interval;
  }
}

// Resizing either backing store can stall presentation for several frames.
// Measure at rest, before Play. Once a shot starts, hold that resolution
// through the return. The HUD has its own surface at native DPI.
export class FlightDetail {
  scale = 1;
  private slowMs = 0;
  private steadyMs = 0;

  update(deltaMs: number, animated: boolean, foreground: boolean, locked = false) {
    const previous = this.scale;
    if (!animated || locked || !foreground) {
      if (!animated) this.scale = 1;
      this.slowMs = this.steadyMs = 0;
    } else if (deltaMs>0 && deltaMs<140) {
      // Reserve a little frame time for the second sky across the glass.
      // Bound the weight of a stalled frame so a single task is harmless.
      this.slowMs = Math.max(0,this.slowMs+Math.min(14,deltaMs-19));
      this.steadyMs = deltaMs<18 ? this.steadyMs+deltaMs : 0;
      if (this.slowMs>=196) {
        this.scale = Math.max(.6,this.scale*.83);
        this.slowMs = 0;
      } else if (this.steadyMs>=8000 && this.scale<1) {
        this.scale = Math.min(1,this.scale/.83);
        this.steadyMs = 0;
      }
    }
    return this.scale !== previous;
  }
}

// A graphics message is only a cue for the camera. The Windows watcher
// requires a stable game surface independently of the visual timeline.
export const approachSeconds = 1.72;

export class Arrival {
  private start: number | null = null;
  private tick = 0;
  private time = 0;
  private at?: number;

  get departure() { return this.at; }
  get sceneTime() { return this.time-approachSeconds; }

  sample(now: number, graphics: boolean, visible: boolean, reduced: boolean, travel?: number) {
    if (this.start===null && (graphics || visible)) {
      this.start=now;
      this.at=travel;
      this.tick=now;
    }
    if (this.start===null) return {exit:0, passing:false};
    // Use the same visual clock for the bank and the lens, even on a
    // dropped frame. A standalone caller may provide just the RAF stamp.
    this.time=this.at!==undefined && travel!==undefined
      ? Math.max(this.time,travel-this.at)
      : this.time+cameraStep(now-this.tick,true);
    this.tick=now;
    const exit=reduced ? Number(visible) : clamp(this.time/approachSeconds);
    // When a mod stalls or a window disappears, restore the status over
    // the moving destination. Flying the camera backwards felt like a cut.
    return { exit, passing:exit>.24 && (visible || now-this.start<2470) };
  }
}
