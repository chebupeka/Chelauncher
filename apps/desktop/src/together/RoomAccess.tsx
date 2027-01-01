import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "../Icon";
import { PlayerHead } from "../PlayerHead";
import { ErrorNote } from "../Panel";
import { ConnectionHelp } from "./RoomMods";
import { useSharing } from "./Sharing";
import type { Profile } from "../api";

export type RoomMode = "offline" | "microsoft";
type Link = { direct: boolean; rttMs: number };
function quality(link?: Link | null) {
  if (!link || link.rttMs === 0) return;
  return link.rttMs < 80 ? "good" : link.rttMs < 160 ? "fair" : "poor";
}
function route(link: Link) {
  return (link.direct ? "Напрямую" : "Ретранслятор") + " · " + link.rttMs + " мс";
}
type Participant = { link: Link | null; nickname: string; connected: boolean; expiresIn: number | null };
export type Status = {
  active: boolean;
  ready: boolean;
  stopping: boolean;
  instanceId: string | null;
  sessionId: string | null;
  profileId: string | null;
  nickname: string | null;
  role: "host" | "guest";
  mode: RoomMode;
  lan: string | null;
  internet: "opening" | "online" | "reconnecting" | null;
  sharingError: string | null;
  link: Link | null;
  participants: Participant[];
  visits?: { nickname: string; at: number }[];
  address: string;
  phase: string;
  log: string[];
  error: string | null;
};
export type Action = (run: () => Promise<unknown>) => Promise<void>;
type Common = { busy: boolean; action: Action };
type ProfileProps = { profile?: Profile; pickProfile: () => void };
const clipboard = (text: string) => invoke("plugin:clipboard-manager|write_text", { text });

export function PlayerLine({ profile, pickProfile }: ProfileProps) {
  return (
    <div className="room-player">
      <PlayerHead profile={profile} size={38} />
      <div>
        <small>Офлайн-профиль</small>
        <strong>{profile?.nickname ?? "Выберите ник"}</strong>
      </div>
      <button className="room-link" onClick={pickProfile}>
        Сменить профиль
      </button>
    </div>
  );
}

export function validCode(text: string) {
  return /^(?:CT1-[\w-]{87,104}|CT2-[\w-]{84,102})$/.test(text.trim());
}

export function JoinByCode({
  profile,
  pickProfile,
  code,
  setCode,
  busy,
  action,
  connect,
}: ProfileProps & Common & { code: string; setCode: (s: string) => void; connect: () => void }) {
  return (
    <>
      <PlayerLine profile={profile} pickProfile={pickProfile} />
      <div className="room-fields">
        <label htmlFor="together-ticket">Код от друга</label>
        <div className="panel-row">
          <input
            id="together-ticket"
            type={validCode(code) ? "password" : "text"}
            className="grow"
            placeholder="Вставьте приглашение"
            autoComplete="new-password"
            autoCapitalize="off"
            value={code}
            disabled={busy}
            maxLength={160}
            spellCheck={false}
            onChange={(e) => setCode(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !busy) connect();
            }}
          />
          <button
            className="panel-action"
            disabled={busy}
            onClick={() =>
              void action(async () => {
                const text = (await invoke<string | null>("plugin:clipboard-manager|read_text"))?.trim();
                if (!text || !validCode(text)) throw new Error("Скопируйте код, который прислал друг.");
                setCode(text);
              })
            }
          >
            <Icon name="clipboard" size={16} />
            Вставить
          </button>
        </div>
        {code && !validCode(code) ? (
          <ErrorNote message="Вставьте код друга целиком." />
        ) : code ? (
          <small>
            {code.trim().startsWith("CT2-")
              ? "Через интернет · Подключайтесь только к знакомым. При поиске прямого маршрута другой игрок может узнать ваш IP-адрес."
              : "Локальная сеть · Подключитесь к одной сети с другом."}
          </small>
        ) : (
          profile && (
            <small>
              Попросите друга создать код для ника {profile.nickname}. Подойдут коды для интернета и локальной сети.
            </small>
          )
        )}
      </div>
      <details className="fold">
        <summary>Не получается войти?</summary>
        <div className="fold-body">
          <ol>
            <li>Если вы в разных сетях, хозяину нужно выбрать «Через интернет» и прислать код CT2-.</li>
            <li>
              Коды CT1- работают только в одной локальной сети. Проверьте разрешения Chelauncher в частной сети Windows.
            </li>
            <li>Выберите одинаковые сборки игры.</li>
            <li>Проверьте ник и попросите новый код. Он действует 10 минут.</li>
          </ol>
          <small>Для каждого игрока нужна своя лицензия Minecraft Java.</small>
        </div>
      </details>
    </>
  );
}

function Invitations({ status, busy, action }: Common & { status: Status }) {
  const [name, setName] = useState("");
  const [ticket, setTicket] = useState<{ name: string; code: string }>();
  const [copied, setCopied] = useState(false);
  const [confirm, setConfirm] = useState("");
  const [showCode, setShowCode] = useState(false);
  const seen = useRef(false);
  const reserved = status.participants.find((p) => p.nickname === ticket?.name);
  const nickname = name.trim();
  const valid = /^[a-zA-Z0-9_]{3,16}$/.test(nickname);
  const canInvite = valid && (!status.internet || status.internet === "online");
  const duplicate = Boolean(
    nickname &&
    [status.nickname, ...status.participants.map((p) => p.nickname)].some(
      (n) => n?.toLowerCase() === nickname.toLowerCase(),
    ),
  );
  useEffect(() => {
    if (ticket && (reserved?.connected || (!reserved && seen.current))) setTicket(undefined);
    if (reserved) seen.current = true;
  }, [ticket, reserved]);
  const invite = () =>
    void action(async () => {
      const code = await invoke<string>("invite_together", { sessionId: status.sessionId, nickname });
      setName("");
      setCopied(false);
      setShowCode(false);
      seen.current = false;
      setTicket({ name: nickname, code });
    });
  const revoke = (p: Participant) =>
    void action(async () => {
      await invoke("revoke_together", { sessionId: status.sessionId, nickname: p.nickname });
      if (ticket?.name === p.nickname) setTicket(undefined);
      setConfirm("");
    });
  return (
    <div className="room-invitations">
      {ticket ? (
        <div className="room-ticket">
          <div className="panel-row">
            <strong className="grow">Код для {ticket.name}</strong>
            <button
              className="panel-action"
              disabled={busy}
              onClick={() =>
                void action(async () => {
                  try {
                    await clipboard(ticket.code);
                    setCopied(true);
                  } catch {
                    setShowCode(true);
                  }
                })
              }
            >
              <Icon name={copied ? "check" : "copy"} size={16} />
              {copied ? "Скопировано" : "Скопировать код"}
            </button>
          </div>
          <small>
            {copied ? "Отправьте код другу в личном сообщении." : "Только для этого ника. Код действует 10 минут."}
          </small>
          {showCode && (
            <input
              aria-label="Код приглашения"
              readOnly
              spellCheck={false}
              autoComplete="off"
              value={ticket.code}
              onFocus={(event) => event.currentTarget.select()}
            />
          )}
          <div className="panel-row">
            <button className="room-link grow" onClick={() => setTicket(undefined)}>
              Пригласить ещё
            </button>
            <button className="room-link" onClick={() => setShowCode(!showCode)}>
              {showCode ? "Скрыть код" : "Показать код"}
            </button>
          </div>
        </div>
      ) : (
        <div className="room-fields">
          <label htmlFor="invite-name">Пригласить друга</label>
          <div className="panel-row">
            <input
              id="invite-name"
              aria-label="Ник друга"
              className="grow"
              maxLength={16}
              disabled={busy}
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Ник друга"
              spellCheck={false}
              autoComplete="off"
              onKeyDown={(e) => {
                if (e.key === "Enter" && canInvite && !duplicate && !busy) invite();
              }}
            />
            <button className="panel-action" disabled={!canInvite || duplicate || busy} onClick={invite}>
              <Icon name="plus" size={16} />
              Создать код
            </button>
          </div>
          {name && !valid && <small>3–16 символов. Подойдут латинские буквы, цифры и знак _.</small>}
          {duplicate && (
            <ErrorNote
              message={
                nickname.toLowerCase() === status.nickname?.toLowerCase()
                  ? "Это ваш ник. Введите ник друга."
                  : "Ник уже занят. Чтобы создать новый код, отзовите прежний."
              }
            />
          )}
        </div>
      )}
      {status.participants.length > 0 && (
        <div className="panel-list">
          {status.participants.map((person) => {
            const left = person.expiresIn ?? 0;
            return (
              <div key={person.nickname} className="panel-item">
                <i
                  data-quality={person.connected ? quality(person.link) : undefined}
                  className={person.connected ? "room-dot connected" : "room-dot"}
                />
                <div>
                  <strong>{person.nickname}</strong>
                  <small className="room-link-stats" title={person.link ? "Задержка между лаунчерами" : undefined}>
                    {person.connected
                      ? person.link
                        ? route(person.link)
                        : "В комнате"
                      : "Ждём входа · " + Math.floor(left / 60) + ":" + String(left % 60).padStart(2, "0")}
                  </small>
                </div>
                {confirm === person.nickname && person.connected ? (
                  <>
                    <button className="panel-action" disabled={busy} onClick={() => setConfirm("")}>
                      Отмена
                    </button>
                    <button className="panel-action room-revoke" disabled={busy} onClick={() => revoke(person)}>
                      Да, отключить
                    </button>
                  </>
                ) : (
                  <button
                    className="panel-action"
                    disabled={busy}
                    onClick={() => (person.connected ? setConfirm(person.nickname) : revoke(person))}
                  >
                    {person.connected ? "Отключить" : "Отозвать код"}
                  </button>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

export function RoomLive({
  status,
  profile,
  pickProfile,
  busy,
  action,
  folder,
}: ProfileProps & Common & { status: Status; folder: React.ReactNode }) {
  const log = useRef<HTMLPreElement>(null);
  const [copied, setCopied] = useState(false);
  const guest = status.role === "guest";
  const sharing = useSharing({ status, busy, action });
  const offline = status.mode === "offline";
  const shared = status.lan || status.internet === "online" || status.internet === "reconnecting";
  const connection = status.internet
    ? status.link
      ? route(status.link)
      : "Интернет"
    : guest || status.lan
      ? "Локальная сеть" + (status.link?.rttMs ? " · " + status.link.rttMs + " мс" : "")
      : null;
  const identity = guest ? "Гость" : status.internet || status.lan ? "Хозяин" : "Без гостей";
  const address = (
    <div className="panel-row">
      <code className="grow">{status.address}</code>
      <button
        className="panel-action"
        onClick={() =>
          void action(async () => {
            await clipboard(status.address);
            setCopied(true);
          })
        }
      >
        <Icon name={copied ? "check" : "copy"} size={15} />
        {copied ? "Скопировано" : "Скопировать адрес"}
      </button>
    </div>
  );
  return (
    <>
      <div className="room-player" role="status">
        <i
          data-quality={status.ready ? quality(status.link) : undefined}
          className={"room-dot" + (status.ready ? " connected" : "")}
        />
        <div>
          <strong>{status.ready && offline ? (guest ? "Вы в комнате" : "Комната готова") : status.phase}</strong>
          <small className="room-link-stats" title={status.link ? "Задержка между лаунчерами" : undefined}>
            {offline ? [status.nickname, identity, connection].filter(Boolean).join(" · ") : "С проверкой Microsoft"}
          </small>
        </div>
        {status.ready && offline && !guest && sharing.button}
      </div>
      {status.ready && offline && !guest && sharing.prompt}
      {status.ready && offline && status.profileId !== profile?.profileId && (
        <div className="panel-row">
          <p className="grow">Для игры выберите ник {status.nickname}.</p>
          <button className="panel-action" onClick={pickProfile}>
            Сменить профиль
          </button>
        </div>
      )}
      {status.ready && offline && !guest && (
        <>
          {status.sharingError && (
            <ErrorNote message={status.sharingError + " Комната доступна вам. Повторите через «Позвать друзей»."} />
          )}
          {status.internet === "reconnecting" && (
            <p className="room-hint" role="status">
              Восстанавливаем связь с ретранслятором. Выдача кодов временно приостановлена.
            </p>
          )}
          {shared && <Invitations busy={busy} status={status} action={action} />}
        </>
      )}
      {status.ready && !offline && (
        <div className="room-fields">
          {address}
          <small>В игре выберите «Сетевая игра» → «Прямое подключение».</small>
        </div>
      )}
      {status.ready && offline && (
        <details className="fold">
          <summary>Подключиться вручную</summary>
          <div className="fold-body">
            <p>В игре выберите «Сетевая игра» → «Прямое подключение». Этот адрес работает только на вашем ПК.</p>
            {address}
          </div>
        </details>
      )}
      {!guest && (
        <details
          className="fold"
          onToggle={(e) => {
            if (e.currentTarget.open && log.current) log.current.scrollTop = log.current.scrollHeight;
          }}
        >
          <summary>Файлы и журнал</summary>
          <div className="fold-body">
            <div className="panel-row">{folder}</div>
            {status.log.length > 0 && (
              <pre ref={log} className="together-log">
                {status.log.join("\n")}
              </pre>
            )}
          </div>
        </details>
      )}
    </>
  );
}

export function LastResult({ status }: { status: Status }) {
  return status.error ? (
    <div className="panel-list">
      <ErrorNote message={status.error} />
      {status.role === "guest" && <ConnectionHelp message={status.error} internet={!!status.internet} />}
      {status.log.length > 0 && (
        <details className="fold">
          <summary>Показать журнал</summary>
          <pre className="together-log">{status.log.join("\n")}</pre>
        </details>
      )}
    </div>
  ) : null;
}
