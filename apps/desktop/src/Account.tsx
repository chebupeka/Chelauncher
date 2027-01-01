import { lazy, Suspense, type ChangeEvent, type CSSProperties, type FormEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { launcherApi, readError, type Profile, type SkinModel } from "./api";
import { type Activity, dayKey, liveStreak, shiftDay, useActivity } from "./activity";
import { Icon, type IconName } from "./Icon";
import { WindowControls } from "./LauncherChrome";
import { PrismMark, useAppearance } from "./prism/appearance";
import { Hotbar } from "./Pickers";
import { PlayerHead, rememberSkin, useSkin, useSkinUrl } from "./PlayerHead";
import { SkinViewer } from "./SkinViewer";
import { readSkinFile } from "./wardrobe/png";
import { recordProfileSkin } from "./wardrobe/library";
const Wardrobe=lazy(()=>import("./wardrobe/Wardrobe").then(module=>({default:module.Wardrobe})));

/** The player's own page: the skin and its arm model, the visit streak, play stats and switching accounts. */
export function AccountPage({ profile, onProfile, onSwitch }: { profile: Profile; onProfile: (profile: Profile) => void; onSwitch: () => void }) {
  const png = useSkin(profile);
  const slim = profile.skinModel === "SLIM";
  const url = useSkinUrl(png, slim);
  const activity = useActivity(profile.profileId);
  const [wardrobe,setWardrobe]=useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const since = new Date(profile.createdAt);

  async function save(action: () => Promise<Profile>, bytes: number[] | null) {
    setBusy(true); setError("");
    try {
      let warning="";
      const archive = async (value:number[]|null, model:SkinModel,name:string)=>{
        try{await recordProfileSkin(profile.profileId,value,model,name)}
        catch{warning="Гардероб не смог записать скин в историю."}
      };
      await archive(png,profile.skinModel,"Предыдущий скин");
      const next = await action();
      await archive(bytes,next.skinModel,"Мой скин");
      setError(warning);
      rememberSkin(next, bytes);
      onProfile(next);
    } catch (reason) { setError(readError(reason)); }
    finally { setBusy(false); }
  }
  async function upload(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      const {bytes, model} = await readSkinFile(file);
      const png = Array.from(bytes);
      await save(() => launcherApi.setProfileSkin(profile.profileId, png, model), png);
    } catch (reason) { setError(readError(reason)); }
  }
  async function changeModel(model: SkinModel) {
    if (model === profile.skinModel) return;
    await save(()=>launcherApi.setProfileSkinModel(profile.profileId,model),png);
  }

  return <div className="page-scroll account-page">
    {wardrobe&&<Suspense fallback={<p role="status">Открываем гардероб…</p>}><Wardrobe profile={profile} png={png} onProfile={onProfile} close={()=>setWardrobe(false)}/></Suspense>}
    <section className="account-stage">
      <SkinViewer src={url} slim={slim} scale={10} />
      <Hotbar label="Модель скина" className="model-picker" value={profile.skinModel} disabled={busy} onChange={model => void changeModel(model)} slots={[
        { value: "CLASSIC", label: "Classic", hint: "Широкие руки, как у Стива", art: <ArmArt slim={false} /> },
        { value: "SLIM", label: "Slim", hint: "Тонкие руки, как у Алекс", art: <ArmArt slim /> },
      ]} />
    </section>
    <section className="account-card">
      <div className="account-identity">
        <PlayerHead profile={profile} size={80} className="account-head" />
        <div><h1>{profile.nickname}</h1><span>Офлайн-аккаунт{Number.isNaN(since.getTime()) ? "" : ` · с ${since.toLocaleDateString("ru-RU", { day: "numeric", month: "long", year: "numeric" })}`}</span></div>
      </div>
      <Streak activity={activity} />
      <div className="account-stats">
        <Stat icon="play" value={String(activity.launches)} label="запусков" />
        <Stat icon="clock" value={playedTime(activity.playedMs)} label="в игре" />
        <Stat icon="cube" value={activity.last?.title ?? "—"} label="последняя игра" />
      </div>
      <Advancements activity={activity} customSkin={Boolean(png)} />
      <div className="account-section">
        <h2>Скин</h2>
        <div className="account-actions">
          <button className="primary-button" disabled={busy} onClick={()=>setWardrobe(true)}>Гардероб</button>
          <button className="secondary-button" disabled={busy} onClick={() => input.current?.click()}><Icon name="download" size={16} />{png ? "Сменить скин" : "Загрузить скин"}</button>
          {png && <button className="secondary-button" disabled={busy} onClick={() => void save(() => launcherApi.clearProfileSkin(profile.profileId), null)}>Вернуть {slim ? "Алекс" : "Стива"}</button>}
          <input ref={input} type="file" accept="image/png" hidden onChange={event => void upload(event)} />
        </div>
        {error && <p className="skin-error" role="alert">{error}</p>}
      </div>
      <button className="account-switch" onClick={onSwitch}><span aria-hidden="true">⇄</span>Сменить аккаунт</button>
    </section>
  </div>;
}

function Stat({ icon, value, label }: { icon: IconName; value: string; label: string }) {
  return <div className="account-stat"><Icon name={icon} size={16} /><strong title={value}>{value}</strong><small>{label}</small></div>;
}

function playedTime(ms: number) {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 60) return `${minutes} мин`;
  const hours = Math.floor(minutes / 60);
  return hours < 10 ? `${hours} ч ${minutes % 60} мин` : `${hours} ч`;
}

function plural(count: number, one: string, few: string, many: string) {
  const tens = count % 100, units = count % 10;
  if (tens >= 11 && tens <= 14) return many;
  return units === 1 ? one : units >= 2 && units <= 4 ? few : many;
}

/** Goals that grow out of the streak and play time; the stack count in the corner is the target. */
function Advancements({ activity, customSkin }: { activity: Activity; customSkin: boolean }) {
  const best = Math.max(activity.best, liveStreak(activity));
  const hours = Math.floor(activity.playedMs / 3600e3);
  const list: { title: string; note: string; art: ReactNode; value: number; goal: number }[] = [
    ...flameTiers.map(tier => ({
      title: tier.title, note: tier.days === 1 ? "Зайти в лаунчер" : `${tier.days} ${plural(tier.days, "день", "дня", "дней")} подряд`,
      art: <Flame size={16} lit days={tier.days} />, value: best, goal: tier.days,
    })),
    { title: "Поехали!", note: "Запустить игру", art: <Icon name="play" size={20} fill />, value: activity.launches, goal: 1 },
    { title: "Сотня запусков", note: "Запустить игру 100 раз", art: <Icon name="bolt" size={20} fill />, value: activity.launches, goal: 100 },
    { title: "Ветеран", note: "10 часов в игре", art: <Icon name="clock" size={20} />, value: hours, goal: 10 },
    { title: "Новое лицо", note: "Загрузить свой скин", art: <Icon name="user" size={20} />, value: customSkin ? 1 : 0, goal: 1 },
  ];
  const done = list.filter(item => item.value >= item.goal).length;
  return <div className="account-section">
    <h2>Достижения<span className="collection-count">{done}/{list.length}</span></h2>
    <div className="advancements">
      {list.map(item => {
        const unlocked = item.value >= item.goal;
        const progress = `${Math.min(item.value, item.goal)}/${item.goal}`;
        return <div key={item.title} className={`advancement ${unlocked ? "done" : ""}`} tabIndex={0} aria-label={`${item.title}: ${item.note}, ${unlocked ? "получено" : progress}`}>
          {item.art}
          {item.goal > 1 && <b className="advancement-goal" aria-hidden="true">{item.goal}</b>}
          {!unlocked && item.goal > 1 && <span className="advancement-progress" aria-hidden="true"><i style={{ width: `${item.value / item.goal * 100}%` }} /></span>}
          <span className="tip" aria-hidden="true"><strong>{item.title}</strong><small>{item.note}{unlocked ? "" : ` · ${progress}`}</small></span>
        </div>;
      })}
    </div>
  </div>;
}

const weekdays = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

/** Days in a row the launcher was opened with this account, and the last four weeks as a calendar of flames. */
function Streak({ activity }: { activity: Activity }) {
  const today = dayKey();
  const streak = liveStreak(activity, today);
  // Columns run Monday to Sunday; the bottom row is the current week.
  const monday = shiftDay(today, -((new Date(`${today}T12:00:00`).getDay() + 6) % 7));
  const days = Array.from({ length: 28 }, (_, index) => shiftDay(monday, index - 21));
  const { colors } = flameTier(streak);
  return <div className={`streak ${streak ? "" : "cold"}`} style={{ "--flame": colors.o, "--flame-hi": colors.y } as CSSProperties}>
    <div className="streak-count">
      <Flame size={64} lit={streak > 0} days={streak} animated />
      <div>
        <strong>{streak}</strong>
        <span>{plural(streak, "день", "дня", "дней")} подряд</span>
        {activity.best > 1 && <small>рекорд {Math.max(activity.best, streak)}</small>}
      </div>
    </div>
    <div className="streak-calendar" aria-label="Заходы за четыре недели">
      {weekdays.map(name => <small key={name} aria-hidden="true">{name}</small>)}
      {days.map(day => {
        if (day > today) return <span key={day} className="streak-day future" />;
        const lit = activity.days.includes(day);
        const date = new Date(`${day}T12:00:00`).toLocaleDateString("ru-RU", { day: "numeric", month: "long" });
        return <span key={day} className={`streak-day ${day === today ? "today" : ""}`} title={`${date}${lit ? "" : " — пропущен"}`} aria-label={`${date}${lit ? ", был заход" : ", пропущен"}`}>{lit && <Flame size={16} lit days={streak} />}</span>;
      })}
    </div>
  </div>;
}

/** Each step of the streak relights the flame in a new colour and is an advancement of its own. */
const flameTiers: { days: number; title: string; colors: Record<string, string> }[] = [
  { days: 1, title: "Первая искра", colors: { d: "#6e1a0c", r: "#d4421a", o: "#ff8a1e", y: "#ffc93b", w: "#fff4b3" } },
  { days: 7, title: "Неделя в огне", colors: { d: "#6b4300", r: "#d8950c", o: "#ffcf33", y: "#fff27d", w: "#ffffff" } },
  { days: 14, title: "Изумрудный жар", colors: { d: "#0b4a1e", r: "#1f9a3a", o: "#4fd45a", y: "#b2f57f", w: "#f2fff0" } },
  { days: 30, title: "Неугасимый", colors: { d: "#0a3542", r: "#178aa3", o: "#33c6da", y: "#8ff1ec", w: "#ecfffd" } },
  { days: 60, title: "Сапфировое пламя", colors: { d: "#0c1f63", r: "#2350c8", o: "#4a8cff", y: "#a2cbff", w: "#eef6ff" } },
  { days: 100, title: "Сотня дней", colors: { d: "#33115e", r: "#7440c0", o: "#a774f2", y: "#d8bcff", w: "#f8f1ff" } },
  { days: 200, title: "Дыхание дракона", colors: { d: "#4f0a47", r: "#b5229f", o: "#ef55d6", y: "#ffa3f1", w: "#fff0fd" } },
  { days: 300, title: "Звезда Незера", colors: { d: "#3c3a52", r: "#8d89b8", o: "#cfcaf0", y: "#f3f0ff", w: "#ffffff" } },
];
const flameTier = (days: number) => flameTiers.filter(tier => days >= tier.days).at(-1) ?? flameTiers[0];
// Red tongues on top and the heat pooled low in the core; the two frames swap like the fire block's animation.
const flameFrames = [
  ["..........d.....", ".........dd.....", ".........dd.....", "........ddd.....", "........drrd....", "...d....drrd....", "...dd..drrrd....", "...dd..droord...", "..drd.ddroord...", "..drrddrooord.d.",
    "..drrddroyord.d.", ".drordrroyyordd.", ".droorroyywordd.", "ddroorroywwyodrd", "droyorooywwyorrd", "droyyooywwwyorrd", "drooyooyyyyyorrd", ".drroooooooorrd.", "..ddrrrrrrrrdd..", "....dddddddd...."],
  [".........d......", ".........dd.....", "........ddd.....", "........drd.....", ".......ddrd.....", "..d....drrrd....", "..d....drord....", "..dd..drrord..d.", "..ddd.drooord.d.", ".drddddroyord.d.",
    "..drddrooyord.d.", ".drrrdroyyyordd.", ".drrrrroywyordd.", "ddoorroyywwordrd", "droooroywwwyorrd", "droooooywwwyorrd", "drooooyyyyyyorrd", ".drroooooooorrd.", "..ddrrrrrrrrdd..", "....dddddddd...."],
];

function pixels(rows: string[], colors: Record<string, string>) {
  return rows.flatMap((row, y) => [...row].flatMap((char, x) => {
    if (!colors[char] || row[x - 1] === char) return [];
    let width = 1;
    while (row[x + width] === char) width++;
    return [<rect key={`${x}:${y}`} x={x} y={y} width={width} height={1} fill={colors[char]} />];
  }));
}

/** The art is a 16×20 grid, so sizes in multiples of 16 keep every pixel crisp; `days` picks the colour. */
function Flame({ size, lit, days = 1, animated = false }: { size: number; lit: boolean; days?: number; animated?: boolean }) {
  const tier = flameTier(days);
  const star = tier === flameTiers.at(-1);
  return <svg className={`pixel-flame ${lit ? "lit" : ""} ${star ? "star" : ""} ${animated && lit ? "animated" : ""}`} style={{ "--flame": tier.colors.o } as CSSProperties} width={size} height={size * 1.25} viewBox="0 0 16 20" shapeRendering="crispEdges" aria-hidden="true">
    {animated && lit ? flameFrames.map((frame, index) => <g key={index} className="flame-frame">{pixels(frame, tier.colors)}</g>) : pixels(flameFrames[0], tier.colors)}
  </svg>;
}

/** A sleeve and a hand: four pixels wide for Steve's arms, three for Alex's. */
function ArmArt({ slim }: { slim: boolean }) {
  const width = slim ? 3 : 4;
  const [sleeve, skin] = slim ? ["#6aa84f", "#f1c39f"] : ["#14a3a3", "#b47d61"];
  return <svg className="arm-art" width="16" height="24" viewBox="0 0 8 12" shapeRendering="crispEdges" aria-hidden="true">
    <rect x="2" y="0" width={width} height="4" fill={sleeve} />
    <rect x="2" y="4" width={width} height="8" fill={skin} />
    <rect x={2 + width - 1} y="0" width="1" height="12" fill="#000" opacity=".22" />
  </svg>;
}

/** Steam-like switcher: remembered accounts as heads watching the cursor, plus a new one. */
export function AccountSwitcher({ profiles, activeId, onPick, onCreated, onClose, online }: { profiles: Profile[]; activeId?: string; onPick: (profile: Profile) => void; onCreated: (profile: Profile) => void; onClose?: () => void; online: boolean }) {
  const { prism } = useAppearance();
  const first = prism && !profiles.length;
  const [adding, setAdding] = useState(profiles.length === 0);
  const [nickname, setNickname] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!onClose) return;
    function closeOnEscape(event: KeyboardEvent) { if (event.key === "Escape") onClose!(); }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  async function create(event: FormEvent) {
    event.preventDefault();
    // Saving the same nickname again would reset its skin, so a known account is just picked.
    const known = profiles.find(profile => profile.nickname === nickname.trim());
    if (known) { onPick(known); return; }
    setBusy(true); setError("");
    try { onCreated(await launcherApi.createOfflineProfile(nickname.trim())); }
    catch (reason) { setError(readError(reason)); }
    finally { setBusy(false); }
  }

  return createPortal(<div className="account-switcher" data-first={first || undefined} role="dialog" aria-modal="true" aria-labelledby="switcher-title" onMouseDown={event => { if (event.target === event.currentTarget) onClose?.(); }}>
    {prism && <><WindowControls online={online} /><div className="signin-brand"><PrismMark />Chelauncher</div></>}
    <h2 id="switcher-title">Кто играет?</h2>
    <div className="switcher-row">
      {profiles.map(profile => <button key={profile.profileId} className={`switcher-account ${profile.profileId === activeId ? "current" : ""}`} onClick={() => onPick(profile)}>
        <PlayerHead profile={profile} size={112} />
        <strong>{profile.nickname}</strong>
      </button>)}
      {adding
        ? <form className="switcher-account switcher-new" onSubmit={create}>
          {!first && <PlayerHead size={112} />}
          <input value={nickname} onChange={event => setNickname(event.target.value)} placeholder="Никнейм" minLength={3} maxLength={16} pattern="[A-Za-z0-9_]{3,16}" title="3–16 символов: латиница, цифры и _" aria-label="Никнейм" autoFocus required disabled={busy} />
          {first && <small>3–16 символов · латиница, цифры и _</small>}
          <button className="primary-button" type="submit" disabled={busy || nickname.trim().length < 3}>{busy ? "Входим…" : "Войти"}</button>
        </form>
        : <button className="switcher-account switcher-add" onClick={() => setAdding(true)}><span aria-hidden="true"><Icon name="plus" size={32} /></span><strong>Новый аккаунт</strong></button>}
    </div>
    {error && <p className="skin-error" role="alert">{error}</p>}
    {onClose && <button className="secondary-button switcher-close" onClick={onClose}>Отмена</button>}
  </div>, document.body);
}
