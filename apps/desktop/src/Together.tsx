import { WorldCopies } from "./WorldCopies";
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { launcherApi, loaderName, readError, type Instance, type Profile } from "./api";
import { Panel, ErrorNote, Tabs } from "./Panel";
import { Icon } from "./Icon";
import { HostForm, useHostForm } from "./together/HostForm";
import {
  JoinByCode,
  LastResult,
  RoomLive,
  validCode,
  type Action,
  type RoomMode,
  type Status,
} from "./together/RoomAccess";
import { ConnectionHelp, RoomMods, type RoomPlan } from "./together/RoomMods";
import "./together.css";

export function useTogether() {
  const [server, setServer] = useState<Status>();
  const [dialog, setDialog] = useState<Instance>();
  const [ticket, setTicket] = useState<string>();
  const [revision, newDialog] = useState(0);
  const owner = useRef("");
  const open = (pack: Instance, invitation?: string) => {
    setTicket(invitation);
    newDialog((n) => n + 1);
    setDialog(pack);
  };
  const close = () => {
    setDialog(undefined);
    setTicket(undefined);
  };
  const sequence = useRef(0);
  const refresh = useCallback(async () => {
    const revision = ++sequence.current;
    const next = await invoke<Status>("together_status");
    if (next && revision === sequence.current) setServer(next);
  }, []);
  useEffect(() => {
    const read = () => {
      if (!document.hidden) void refresh().catch(() => {});
    };
    document.addEventListener("visibilitychange", read);
    read();
    const timer = dialog || server?.active ? setInterval(read, dialog ? 1000 : 4000) : undefined;
    return () => {
      document.removeEventListener("visibilitychange", read);
      clearInterval(timer);
      sequence.current++;
    };
  }, [dialog, server?.active, refresh]);
  return {
    dialog,
    open,
    selectCopy: (pack: Instance) => {
      setTicket(undefined);
      setDialog(pack);
    },
    close,
    server,
    refresh,
    ticket,
    revision,
    owner,
  };
}
type Controller = ReturnType<typeof useTogether>;
export function TogetherShortcut({ control, instances }: { control: Controller; instances: Instance[] }) {
  const server = control.server;
  const pack = instances.find((i) => i.id === server?.instanceId);
  return server?.active && pack ? (
    <button className="together-indicator" title={server.phase} onClick={() => control.open(pack)}>
      <i className={server.ready ? "connected" : ""} />
      {pack.displayName.startsWith("Together · ") ? pack.displayName : "Together · " + pack.displayName}
    </button>
  ) : null;
}

type Page = RoomMode | "join";
type Props = {
  control: Controller;
  pack: Instance;
  profile?: Profile;
  launching: boolean;
  play: (pack: Instance, sessionId: string) => void;
  pickProfile: () => void;
  onInstalled: (instance: Instance) => void;
  friends: () => void;
  invited: boolean;
};

export function Together({
  control,
  pack,
  profile,
  launching,
  play,
  pickProfile,
  onInstalled,
  friends,
  invited,
}: Props) {
  const { server, close } = control;
  const current = server?.instanceId === pack.id ? server : undefined;
  const active = !!server?.active;
  const [page, setPage] = useState<Page>(() =>
    current?.active
      ? current.role === "guest"
        ? "join"
        : current.mode
      : control.ticket !== undefined
        ? "join"
        : "offline",
  );
  const [copies, setCopies] = useState(false);
  const [code, changeCode] = useState(control.ticket ?? "");
  const [preview, setPreview] = useState<RoomPlan>();
  const [bypass, allowBypass] = useState(false);
  const [step, stage] = useState("");
  function setCode(value: string) {
    setError("");
    setPreview(undefined);
    allowBypass(false);
    changeCode(value);
  }
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const form = useHostForm(pack, !active && page !== "join");
  const isGuest = current?.role === "guest";
  const canPlay =
    current?.ready && current.mode === "offline" && current.sessionId && current.profileId === profile?.profileId;
  const canJoin = !!profile && validCode(code);
  const action: Action = async (run) => {
    if (busy) return;
    setError("");
    setBusy(true);
    try {
      await run();
      await control.refresh();
    } catch (e) {
      setError(readError(e));
    } finally {
      setBusy(false);
    }
  };
  function choose(next: Page) {
    if (next === page) return;
    form.reset();
    setCode("");
    setError("");
    setPage(next);
  }
  function connect(how: "check" | "direct" | "sync" = "check") {
    if (!profile || !canJoin || launching) return;
    void action(async () => {
      const args = { instanceId: pack.id, profileId: profile.profileId, code: code.trim() };
      let target = pack;
      let owner = preview?.owner ?? "";
      try {
        if (how === "check") {
          stage("Сверяем моды…");
          try {
            const info = await invoke<RoomPlan>("together_inspect", args);
            owner = info.owner;
            if (info.names.length) {
              setPreview(info);
              return;
            }
          } catch (e) {
            allowBypass(!/У хозяина |Код уже |для другого ника/.test(readError(e)));
            throw e;
          }
        }
        if (how === "sync" && preview) {
          stage("Готовим сборку…");
          setPreview(undefined);
          target = await invoke<Instance>("together_sync", {
            id: preview.id,
            instanceId: pack.id,
            profileId: profile.profileId,
          });
          onInstalled(target);
        }
        stage("Входим…");
        await invoke("join_together", { ...args, instanceId: target.id });
        control.owner.current = owner;
        setCode("");
        if (target.id !== pack.id) control.selectCopy(target);
      } finally {
        stage("");
      }
    });
  }
  const folderMode = active ? current?.mode : page;
  const folder =
    folderMode && folderMode !== "join" && !(active && isGuest) ? (
      <>
        {!active && (
          <button className="secondary-button" disabled={busy} onClick={() => setCopies(true)}>
            <Icon name="layers" size={16} />
            Мир и копии
          </button>
        )}
        <button
          className="secondary-button"
          disabled={busy}
          onClick={() => void action(() => invoke("together_folder", { instanceId: pack.id, mode: folderMode }))}
        >
          <Icon name="folder" size={16} />
          Папка сервера
        </button>
      </>
    ) : null;
  const footer = active ? (
    current ? (
      <>
        <button
          className="danger-button"
          disabled={busy || current.stopping}
          onClick={() => void action(() => invoke("stop_together"))}
        >
          {isGuest
            ? current.ready
              ? "Выйти из комнаты"
              : "Отменить вход"
            : current.stopping
              ? "Сохранение…"
              : "Закрыть комнату"}
        </button>
        {current.mode === "offline" && current.ready && (
          <button
            className="primary-button room-primary"
            disabled={busy || launching || !canPlay}
            onClick={() => {
              if (canPlay && current.sessionId) play(pack, current.sessionId);
            }}
          >
            <Icon name="play" fill size={16} />
            {launching ? "Игра запущена" : "Войти в игру"}
          </button>
        )}
      </>
    ) : null
  ) : page === "join" ? (
    preview ? (
      <>
        <button className="room-link" disabled={busy} onClick={() => setPreview(undefined)}>
          Назад
        </button>
        <button className="secondary-button" disabled={busy || launching} onClick={() => connect("direct")}>
          Войти без изменений
        </button>
        <button className="primary-button room-primary" disabled={busy || launching} onClick={() => connect("sync")}>
          Установить в копию
        </button>
      </>
    ) : (
      <>
        {bypass && (
          <button className="room-link" disabled={busy || launching} onClick={() => connect("direct")}>
            Войти без сверки
          </button>
        )}
        <button
          className="primary-button room-primary"
          disabled={!canJoin || busy || launching}
          onClick={() => connect()}
        >
          {step || (launching ? "Игра запущена" : "Подключиться")}
          <Icon name="arrow" size={16} />
        </button>
      </>
    )
  ) : (
    <>
      <div className="room-eula">
        <label>
          <input
            type="checkbox"
            checked={form.accepted}
            disabled={busy}
            onChange={(e) => form.setAccepted(e.currentTarget.checked)}
          />
          Принимаю условия Minecraft Java
        </label>
        <button
          className="room-link"
          disabled={busy}
          onClick={() => void action(() => launcherApi.openLink("https://www.minecraft.net/ru-ru/eula"))}
        >
          Читать условия ↗
        </button>
      </div>
      <button
        className="primary-button room-primary"
        disabled={!form.ready || busy || (page === "offline" && !profile)}
        onClick={() => void action(() => form.start(page, profile))}
      >
        {form.scanning ? "Проверяем моды…" : "Создать комнату"}
      </button>
    </>
  );
  return (
    <Panel
      title="Chelauncher Together"
      kicker={pack.displayName + " · " + loaderName(pack.loader.loaderType) + " " + pack.minecraftVersion}
      busy={busy}
      close={close}
      className="together"
      footer={footer}
    >
      {copies && page !== "join" && (
        <WorldCopies packs={[pack]} initialId={pack.id} room={page} close={() => setCopies(false)} />
      )}
      {profile && ((active && current?.mode === "offline" && !isGuest && current.ready) || invited) && (
        <button className="room-link friend-shortcut" disabled={busy} onClick={friends}>
          <Icon name="friends" size={17} />
          {invited ? "Новое приглашение" : "Друзья"}
        </button>
      )}
      <ErrorNote message={error} />
      {error && page === "join" && !active && (
        <ConnectionHelp message={error} internet={code.trim().startsWith("CT2-")} />
      )}

      {active ? (
        current ? (
          <RoomLive
            key={current.sessionId}
            folder={folder}
            status={current}
            profile={profile}
            pickProfile={pickProfile}
            action={action}
            busy={busy}
          />
        ) : (
          <p className="panel-note">Другая комната уже открыта. Нажмите Together вверху окна.</p>
        )
      ) : (
        <>
          <Tabs<"offline" | "join">
            items={[
              ["offline", "Создать"],
              ["join", "Войти по коду"],
            ]}
            value={page === "join" ? "join" : "offline"}
            change={(next) => {
              if (next === "join" || page === "join") choose(next);
            }}
            disabled={busy}
          />
          {!error &&
            !preview &&
            !code &&
            current &&
            current.sessionId &&
            (isGuest ? page === "join" : page === current.mode) && <LastResult status={current} />}
          {page === "join" ? (
            preview ? (
              <RoomMods plan={preview} />
            ) : (
              <JoinByCode
                profile={profile}
                code={code}
                setCode={setCode}
                action={action}
                busy={busy}
                pickProfile={pickProfile}
                connect={connect}
              />
            )
          ) : (
            <HostForm
              setMode={choose}
              folder={folder}
              form={form}
              mode={page}
              profile={profile}
              busy={busy}
              pickProfile={pickProfile}
            />
          )}
        </>
      )}
    </Panel>
  );
}
