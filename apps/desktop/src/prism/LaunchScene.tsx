import { type CSSProperties, useEffect, useLayoutEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { inTauri } from "../api";
import type { Meter } from "../LaunchMeter";
import { Icon } from "../Icon";
import { clamp, ease } from "./cel";
import { paintTrace, TraceClock } from "./flightTrace";
import { flightArt, hasArt, loadArt, retainFlight } from "./art";
import { useAppearance } from "./appearance";
import { themes } from "./theme";
import { createLens, type Lens } from "./lens";
import { drawSky, foregroundEnd, prepareFlight, type Landing } from "./sky";
import { Arrival, FlightDetail, MotionClock, approachSeconds, dueFrame } from "./flightClock";

type Scene = { flight: boolean; idle: boolean; signin: boolean; meter: Meter };

/**
 * IPC only supplies events. The shot has its own clock so a stalled download
 * never freezes the camera. JVM creation is not a request to leave the shot.
 */
export function PrismSky({ flight, idle, signin, meter }: Scene) {
  const { theme } = useAppearance();
  const ref = useRef<HTMLCanvasElement>(null);
  const scene = useRef({ flight, idle, signin, meter, theme });
  const wake = useRef<(invalidate?: boolean) => void>(() => {});
  useLayoutEffect(() => {
    scene.current = { flight, idle, signin, meter, theme };
    wake.current();
  }, [flight, idle, signin, meter, theme]);
  useLayoutEffect(() => {
    let active = true;
    void loadArt([themes[theme].sky]).then(() => { if (active) wake.current(true); });
    void loadArt(flightArt(theme)).then(() => {
      if (!active) return;
      if (hasArt(themes[theme].sky)) retainFlight(theme);
      wake.current(true);
      if (!scene.current.flight && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
        void prepareFlight(theme);
      }
    });
    return () => { active = false; };
  }, [theme]);

  useLayoutEffect(() => {
    const canvas = ref.current!;
    const p = canvas.getContext("2d", { alpha: false });
    if (!p) return;
    const reduce = matchMedia("(prefers-reduced-motion: reduce)");
    let width = 0, height = 0, frame = 0, painted = "";
    let time = 0;
    let previous: number | null = null;

    let dx = 0, dy = 0, hover = 0, mx = 0, my = 0, overButton = false;
    let aside = Number(scene.current.signin);
    let age: number | null = null, returning = false;
    let playY: number | undefined;
    let arrival = new Arrival();
    let rejoinAt: number | null = null;
    const settleSeconds = 1.14;
    const detail = new FlightDetail();
    const clock = new MotionClock();
    let landing: Landing | undefined;
    let current = scene.current.theme;
    let lens: Lens | null | undefined;
    let softwareFlight=false;
    let outgoing: HTMLCanvasElement | null = null, changed = 0;
    function release() {
      if (outgoing) outgoing.width = outgoing.height = 1;
      outgoing = null;
      rejoinAt = null;
      returning = false;
    }
    function dissolve(now: number, fromFlight: boolean) {
      // Snapshot the composited view before resetting the camera or DPI.
      // An interrupted flight might be anywhere in the tunnel.
      release();
      outgoing = document.createElement("canvas");
      outgoing.width=canvas.width;
      outgoing.height=canvas.height;
      outgoing.getContext("2d",{alpha:false})?.drawImage(canvas,0,0);
      changed=now;
      returning=fromFlight;
    }
    function schedule() {
      if (!frame && !document.hidden) frame = requestAnimationFrame(paint);
    }
    function paint(now: number) {
      frame = 0;
      if (document.hidden || !width || !height) return;
      const { flight, idle, signin, meter, theme: requested } = scene.current;
      const animated = (idle || flight) && !reduce.matches;
      const moving = flight || age !== null || returning || outgoing !== null;
      const foreground = document.hasFocus();
      const elapsed = previous===null ? 0 : Math.max(0,now-previous);
      if (animated && previous!==null && !dueFrame(elapsed,foreground) && flight === (age !== null)) {
        schedule();
        return;
      }
      previous = now;
      if (!flight && age!==null) {
        if (animated && elapsed<600) {
          if (arrival.sceneTime >= (foregroundEnd-1)*approachSeconds) {
            // Swing back to Play around the same visible disk without
            // resetting its orbital clock.
            release();
            returning=true;
            time=arrival.sceneTime;
            rejoinAt=Math.max(0,time);
          } else dissolve(now,true);
        }
        age=null;
      }
      const software=lens===null && animated && (flight || returning);
      if (detail.update(elapsed, animated, foreground, moving) || software!==softwareFlight) {
        softwareFlight=software;
        fit();
      }
      const delta = clock.step(elapsed,foreground);
      if (animated) time += delta;
      if (requested!==current && hasArt(themes[requested].sky)) {
        if (animated && !flight && (!returning || rejoinAt!==null) && hasArt(themes[current].sky)) dissolve(now,false);
        current=requested;
      }
      if (outgoing && (!animated || flight || now-changed>=690)) release();
      if (rejoinAt!==null && (!animated || flight || time-rejoinAt>=settleSeconds)) release();
      if (animated && lens===undefined) {
        try { lens = createLens(); }
        catch { lens = null; }
      }
      if (canvas.dataset.theme!==current) canvas.dataset.theme=current;

      if (flight) {
        if (age === null) {
          age = 0;
          arrival = new Arrival();
          // The bottom inset is clamped on short and tall windows. Use the
          // centre of the actual button once, before its fold finishes.
          const button=canvas.parentElement?.querySelector(".quick-controls .play-button")?.getBoundingClientRect();
          playY=button?.height ? (button.top+button.height/2-canvas.getBoundingClientRect().top)/height : undefined;
        } else age += delta;
        landing = meter.scene;
      }
      const {exit, passing} = age === null
        ? {exit:0, passing:false}
        : arrival.sample(now,meter.boot==="graphics",meter.windowVisible,reduce.matches,age);
      meter.presenting.current = flight && animated && exit < 1;
      canvas.parentElement?.toggleAttribute("data-passing", flight && passing);
      canvas.parentElement?.toggleAttribute("data-returning", returning);
      if (!animated) {
        const key = [flight,signin,landing,exit,width,height,current].join("-");
        if (key === painted) return;
        painted = key;
      } else painted = "";
      const approach = 1-Math.exp(-elapsed/140);
      aside += (Number(signin)-aside)*(signin || !animated ? 1 : approach);
      dx += ((animated && !flight ? mx : 0)-dx)*approach;
      dy += ((animated && !flight ? my : 0)-dy)*approach;
      hover += ((animated && overButton && !flight ? 1 : 0)-hover)*approach;
      drawSky(p!, width, height, reduce.matches ? 4 : time, {
        travel: reduce.matches && flight ? 4.65 : age, playY,
        exit: rejoinAt!==null && time<0 ? 1+time/approachSeconds : exit,
        rejoin: rejoinAt!==null ? clamp((time-rejoinAt)/settleSeconds) : undefined,
        dx: animated ? dx : 0, dy: animated ? dy : 0, hover: animated ? hover : 0,
        landing, sceneTime:reduce.matches ? 0 : rejoinAt!==null ? time : arrival.sceneTime,
        aside, theme: current, lens: animated ? lens : null,
      });
      if (outgoing) {
        p!.globalAlpha = 1-ease((now-changed)/690);
        p!.drawImage(outgoing,0,0,width,height);
        p!.globalAlpha = 1;
      }
      if (animated && !moving && foreground) lens?.warm(current);
      if (animated) schedule();
    }
    function fit() {
      const pixels = width*height;
      // The projection and the original paintings top out at 1672 × 941.
      // Upsampling the sky twice buys no additional texture detail.
      const budget=reduce.matches ? 4_000_000 : 1672*941;
      const full = Math.min(devicePixelRatio,2,Math.sqrt(budget/pixels));
      const desired=Math.max(Math.sqrt(560_000/pixels),full*detail.scale);
      // Only the moving sky trades resolution for time on software-only
      // systems. The DOM and progress text stay at the screen's native DPI.
      const cap=softwareFlight ? Math.sqrt(470_000/pixels) : full;
      const ratio = Math.min(full,cap,desired);
      const w = Math.round(width*ratio), h = Math.round(height*ratio);
      if (canvas.width!==w) canvas.width=w;
      if (canvas.height!==h) canvas.height=h;
      p!.setTransform(canvas.width/width, 0, 0, canvas.height/height, 0, 0);
      painted = "";
    }
    function resize() {
      width = canvas.clientWidth;
      height = canvas.clientHeight;
      if (!width || !height) return;
      fit();
      previous = null;
      schedule();
    }
    function pointer(event: PointerEvent) {
      if (!width || !height) return;
      mx = (event.clientX/width-.5)*27;
      my = (event.clientY/height-.5)*18;
      overButton = !!(event.target as Element).closest?.(".play-button");
    }
    function leave() {
      mx = my = 0;
      overButton = false;
    }
    function visibility() {
      if (document.hidden) {
        cancelAnimationFrame(frame);
        frame = 0;
      } else {
        previous = null;
        schedule();
      }
    }
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    resize();
    wake.current = (invalidate) => {
      if (invalidate) painted = "";
      schedule();
    };
    document.addEventListener("pointermove", pointer);
    document.addEventListener("pointerleave", leave);
    document.addEventListener("visibilitychange", visibility);
    reduce.addEventListener("change", resize);
    return () => {
      release();
      scene.current.meter.presenting.current = false;
      lens?.dispose();
      wake.current = () => {};
      canvas.parentElement?.removeAttribute("data-passing");
      canvas.parentElement?.removeAttribute("data-returning");
      observer.disconnect();
      cancelAnimationFrame(frame);
      document.removeEventListener("pointermove", pointer);
      document.removeEventListener("pointerleave", leave);
      document.removeEventListener("visibilitychange", visibility);
      reduce.removeEventListener("change", resize);
    };
  }, []);
  return <canvas ref={ref} className="prism-sky" aria-hidden="true" />;
}

const phases = {
  java: "Запуск Java",
  loader: "Подготовка загрузчика",
  mods: "Загрузка модов",
  client: "Запуск Minecraft",
  graphics: "Подготовка графики",
};
function label(meter: Meter) {
  if (meter.cancelling) return "Отменяем запуск…";
  if (!meter.running) return meter.stage;
  if (meter.windowVisible || !meter.boot) return "Открываем окно игры…";
  return phases[meter.boot];
}
function Elapsed() {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const start = performance.now();
    const timer = window.setInterval(() => setSeconds(Math.floor((performance.now()-start)/1000)), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return <span aria-label={`С начала запуска прошло ${seconds} с`}>{Math.floor(seconds/60)}:{String(seconds%60).padStart(2,"0")}</span>;
}
const files = new Intl.NumberFormat("ru-RU");
const rate = new Intl.NumberFormat("ru-RU", { maximumFractionDigits: 1 });
function speed(bytes: number) {
  if (bytes < 1024) return "";
  return bytes >= 1024*1024 ? rate.format(bytes/1048576)+" МБ/с" : files.format(Math.round(bytes/1024))+" КБ/с";
}

/** The rail has its own local clock. JVM status changes never remount it. */
function FlightProgress({ meter, known, stage }: { meter: Meter; known: boolean; stage: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const target = useRef({ id: "", value: null as number | null });
  const invalidate = useRef(() => {});
  useLayoutEffect(() => {
    target.current = { id: meter.stage, value: known ? clamp(meter.filesDone/meter.filesPlanned) : null };
    invalidate.current();
  }, [known, meter.stage, meter.filesDone, meter.filesPlanned]);

  useLayoutEffect(() => {
    const canvas=ref.current!;
    // Keep this small strip on the CPU. Compiling its gradient and mask
    // shaders on first use can stall the entire flight on integrated GPUs.
    const p=canvas.getContext("2d",{willReadFrequently:true});
    if (!p) return;
    const reduce=matchMedia("(prefers-reduced-motion: reduce)");
    const clock=new TraceClock();
    let w=0, h=0, frame=0;
    function schedule() {
      if (!frame && !document.hidden) frame=requestAnimationFrame(draw);
    }
    function draw(now: number) {
      frame=0;
      if (!w || !h || document.hidden) return;
      clock.update(now,target.current.id,target.current.value,reduce.matches);
      paintTrace(p!,w,h,clock,reduce.matches);
      if (!reduce.matches) schedule();
    }
    const observer=new ResizeObserver(() => {
      w=canvas.clientWidth;
      h=canvas.clientHeight;
      if (!w || !h) return;
      const scale=Math.min(2,devicePixelRatio);
      canvas.width=Math.round(w*scale);
      canvas.height=Math.round(h*scale);
      p.setTransform(canvas.width/w,0,0,canvas.height/h,0,0);
      schedule();
    });
    observer.observe(canvas);
    document.addEventListener("visibilitychange",schedule);
    reduce.addEventListener("change",schedule);
    invalidate.current=schedule;
    return () => {
      invalidate.current=() => {};
      cancelAnimationFrame(frame);
      observer.disconnect();
      document.removeEventListener("visibilitychange",schedule);
      reduce.removeEventListener("change",schedule);
    };
  }, []);
  return (
    <div className="flight-progress" role="progressbar" aria-label="Подготовка игры"
      aria-valuenow={known ? meter.percent! : undefined} aria-valuetext={known ? undefined : stage}>
      <canvas ref={ref} aria-hidden="true" />
    </div>
  );
}

type Heading = { stage: string; percent: number | null };
function FlightHeading({ stage, percent, revealed }: Heading & { revealed: boolean }) {
  const title=useRef<HTMLHeadingElement>(null);
  const last=useRef<Heading>({stage,percent});
  const [old,setOld]=useState<Heading & { revision: number; style: CSSProperties }>();
  useLayoutEffect(() => {
    const previous=last.current;
    last.current={stage,percent};
    if (!revealed || previous.stage===stage || !title.current) return;
    // JVM packets can be just 115 ms apart. If the next line is still
    // invisible, replace its text without restarting the current fade.
    // Otherwise depart from the brightness and position already on screen.
    const current=getComputedStyle(title.current);
    const ink=current.getPropertyValue("--flight-ink").trim() || "1";
    if (Number(ink)<.01) return;
    const style={
      "--depart-ink": ink,
      "--depart-top": current.top==="auto" ? "0px" : current.top,
    } as CSSProperties;
    setOld(prior=>({ ...previous, style, revision:(prior?.revision ?? 0)+1 }));
  },[stage,percent,revealed]);
  function amount(value: number | null) {
    return value!==null && <strong>{value}<small>%</small></strong>;
  }
  // Keep the new heading in the accessibility tree throughout the transition.
  // The old baseline fades out before the next one becomes visible.
  return (
    <div className="flight-label" role="status">
      <div className="flight-stage" key={old?.revision ?? 0} data-changing={old ? "" : undefined}>
        <h2 ref={title}>{stage}{amount(percent)}</h2>
        {old && <div aria-hidden="true" style={old.style}>
          {old.stage}{amount(old.percent === null ? null : percent ?? old.percent)}
        </div>}
      </div>
    </div>
  );
}

function FlightData({ meter, known }: { meter: Meter; known: boolean }) {
  // Reserve the same two columns for all packets. A change in the number
  // of bytes, or in the rate's units, must not move either outside label.
  const rateText=speed(meter.speed);
  const summary=known ? files.format(meter.filesDone)+" / "+files.format(meter.filesPlanned) : "";
  const [last,save]=useState({ summary, rateText });
  // Hold both strings through their fade, including when a transfer stalls.
  if (known && (summary!==last.summary || (rateText && rateText!==last.rateText))) {
    save({summary, rateText:rateText || last.rateText});
  }
  return (
    <div className="flight-data" data-known={known || undefined}>
      <span className="flight-title" title={meter.title}>{meter.title}</span>
      <span className="flight-stats" aria-hidden={!known} data-speed={rateText ? "" : undefined}>
        <span>{last.summary}</span>
        <span aria-hidden={!rateText}>{last.rateText}</span>
      </span>
      <Elapsed />
    </div>
  );
}

export function LaunchScene({ meter }: { meter: Meter }) {
  const ref = useRef<HTMLDialogElement>(null);
  // The first IPC reply often replaces the placeholder before the caption
  // can be seen. Only crossfade headings the player has actually seen.
  const [revealed,setRevealed]=useState(false);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    dialog.focus({ preventScroll: true });
    return () => dialog.close();
  }, []);
  const known = !meter.indeterminate && !meter.running && meter.percent !== null;
  const stage = label(meter);
  return (
    <dialog ref={ref} className="prism-flight" aria-label="Запуск игры" aria-modal="true"
      onCancel={(event) => { event.preventDefault(); meter.background(); }}>
      <div className="prism-drag" data-tauri-drag-region />
      <button className="flight-minimize" aria-label="Свернуть" title="Свернуть"
        onClick={() => { if (inTauri()) void getCurrentWindow().minimize(); }}>
        <Icon name="minimize" size={17} />
      </button>
      <div className="flight-information" onAnimationStart={event => {
        if (event.target===event.currentTarget) setRevealed(true);
      }}>
        <div className="flight-caption">
          <FlightHeading stage={stage} percent={known ? meter.percent : null} revealed={revealed} />
          <FlightProgress meter={meter} known={known} stage={stage} />
          <FlightData meter={meter} known={known} />
        </div>
        <div className="flight-actions">
          <button onClick={meter.background} title="Продолжить в фоне (Esc)">
            <Icon name="arrow" size={15} /> В фон
          </button>
          {!meter.starting && !meter.running && (
            <button disabled={meter.cancelling} onClick={() => void meter.cancel()}>
              <Icon name="close" size={15} /> Отменить запуск
            </button>
          )}
        </div>
      </div>
    </dialog>
  );
}
