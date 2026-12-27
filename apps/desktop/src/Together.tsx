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
import "./together.css";

export function useTogether() {
  const [server, setServer] = useState<Status>();
  const [dialog, open] = useState<Instance>();
  const sequence = useRef(0);
  const refresh = useCallback(async () => {
    const revision = ++sequence.current;
    const next = await invoke<Status>("together_status");
    if (next && revision === sequence.current) setServer(next);
  }, []);
  useEffect(() => {
    const read = () => void refresh().catch(() => {});
    read();
    const timer = dialog || server?.active ? setInterval(read, dialog ? 1000 : 4000) : undefined;
    return () => {
      clearInterval(timer);
      sequence.current++;
    };
  }, [dialog, server?.active, refresh]);
  return { dialog, open, close: () => open(undefined), server, refresh };
}
type Controller = ReturnType<typeof useTogether>;
export function TogetherShortcut({ control, instances }: { control: Controller; instances: Instance[] }) {
  const server = control.server;
  const pack = instances.find((i) => i.id === server?.instanceId);
  return server?.active && pack ? (
    <button className="together-indicator" title={server.phase} onClick={() => control.open(pack)}>
      <i className={server.ready ? "connected" : ""} />
      Together · {pack.displayName}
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
};

export function Together({ control, pack, profile, launching, play, pickProfile }: Props) {
  const { server, close } = control;
  const current = server?.instanceId === pack.id ? server : undefined;
  const active = !!server?.active;
  const [page, setPage] = useState<Page>(() =>
    current?.active ? (current.role === "guest" ? "join" : current.mode) : "offline",
  );
  const [code, setCode] = useState("");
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
  function connect() {
    if (!profile || !canJoin) return;
    void action(async () => {
      await invoke("join_together", { instanceId: pack.id, profileId: profile.profileId, code: code.trim() });
      setCode("");
    });
  }
  const folderMode = active ? current?.mode : page;
  const folder =
    folderMode && folderMode !== "join" && !(active && isGuest) ? (
      <button
        className="secondary-button"
        disabled={busy}
        onClick={() => void action(() => invoke("together_folder", { instanceId: pack.id, mode: folderMode }))}
      >
        <Icon name="folder" size={16} />
        Папка сервера
      </button>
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
    <button className="primary-button room-primary" disabled={!canJoin || busy} onClick={connect}>
      Подключиться
      <Icon name="arrow" size={16} />
    </button>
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
      <ErrorNote message={error} />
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
          {current && current.sessionId && (isGuest ? page === "join" : page === current.mode) && (
            <LastResult status={current} />
          )}
          {page === "join" ? (
            <JoinByCode
              profile={profile}
              code={code}
              setCode={setCode}
              action={action}
              busy={busy}
              pickProfile={pickProfile}
              connect={connect}
            />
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
