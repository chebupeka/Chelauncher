import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Profile, Instance } from "../api";
import { timePlayed } from "../personalization";
import { ErrorNote, Panel, Tabs } from "../Panel";
import { Icon } from "../Icon";
import { roomVersion, type Connections, type Friend } from "./useFriends";
import type { Status } from "./RoomAccess";
import "./friends.css";

function Face({ name }: { name: string }) {
  const hash = Array.from(name).reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 73);
  return (
    <svg className="friend-face" viewBox="0 0 8 8" shapeRendering="crispEdges" aria-hidden="true">
      <path fill={"hsl(" + (hash % 360) + " 34% 64%)"} d="M0 0h8v8H0z" />
      <path
        fill={"hsl(" + ((hash * 19) % 360) + " 35% 33%)"}
        d={hash % 2 ? "M0 0h8v4H7V2H5v1H2V2H1v2H0z" : "M0 0h8v3H5V2H3v1H1v2H0z"}
      />
      <path fill="#fff" d="M1 4h2v1H1zM5 4h2v1H5z" />
      <path fill="#141724" d="M2 4h1v1H2zM5 4h1v1H5zM3 6h2v1H3z" />
    </svg>
  );
}
function description(p: Friend) {
  return p.nickname + (p.notice?.code ? " приглашает тебя в свой мир" : " просит приглашение");
}
export function FriendToast({ connections: c }: { connections: Connections }) {
  const { pending } = c;
  const notice = pending?.notice?.id;
  const [hidden, hide] = useState("");
  const [hover, point] = useState(false);
  const [focused, focus] = useState(false);
  useEffect(() => {
    if (!notice || hover || focused || c.open) return;
    const timer = setTimeout(() => hide(notice), 10000);
    return () => clearTimeout(timer);
  }, [notice, hover, focused, c.open]);
  useEffect(() => {
    point(false);
    focus(false);
  }, [notice, c.open]);
  if (!pending?.notice || c.open || hidden === notice) return null;
  return (
    <aside
      className="friend-toast"
      role="status"
      onMouseEnter={() => point(true)}
      onMouseLeave={() => point(false)}
      onFocus={() => focus(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget)) focus(false);
      }}
    >
      <Face name={pending.nickname} />
      <button
        onClick={() => {
          hide(pending.notice!.id);
          c.show(true);
        }}
      >
        {description(pending)}
        <small>Открыть</small>
      </button>
      <button
        className="icon-button"
        disabled={c.loading}
        aria-label="Скрыть приглашение"
        onClick={() => hide(pending.notice!.id)}
      >
        <Icon name="close" size={16} />
      </button>
    </aside>
  );
}

type Props = {
  connections: Connections;
  profile: Profile;
  packs: Instance[];
  room?: Status;
  enter: (pack: Instance, code: string) => void;
  create: () => void;
};
type Page = "list" | "recent" | "add";
export function Friends({ connections: c, profile, packs, room, enter, create }: Props) {
  const [page, setPage] = useState<Page>(c.enabled ? "list" : "add");
  const [code, type] = useState("");
  const [message, tell] = useState("");
  const [remove, confirm] = useState("");
  const [choice, choose] = useState("");
  const canInvite =
    room?.active &&
    room.ready &&
    room.role === "host" &&
    room.mode === "offline" &&
    room.profileId === profile.profileId &&
    (room.lan || room.internet === "online");
  const choosePage = (value: Page) => {
    setPage(value);
    confirm("");
    tell("");
  };
  function visit(p: Friend) {
    const note = p.notice;
    if (!note?.code) return;
    const pack =
      packs.find((x) => x.id === choice && roomVersion(x) === note.game) ??
      packs.find((x) => roomVersion(x) === note.game);
    if (!pack) return;
    void c.action("dismiss", note.id);
    c.show(false);
    enter(pack, note.code);
  }
  async function request(p: Friend, invite: boolean) {
    tell("");
    if (await c.action(invite ? "invite" : "ask", p.nickname)) {
      tell(invite ? "Приглашение отправлено" : "Попросили новый код");
      if (invite && p.notice && !p.notice.code) void c.action("dismiss", p.notice.id);
    }
  }
  const matching = (p: Friend) => packs.filter((pack) => roomVersion(pack) === p.notice?.game);
  const sorted = [...c.friends].sort(
    (a, b) =>
      Number(!!b.notice) - Number(!!a.notice) ||
      Number(b.online) - Number(a.online) ||
      a.nickname.localeCompare(b.nickname),
  );
  const tabItems: [Page, string][] = [
    ["list", "Друзья"],
    ["recent", "Недавние"],
    ["add", c.enabled ? "Добавить" : "Подключить"],
  ];
  return (
    <Panel
      title="Друзья"
      kicker={profile.nickname + " · Together"}
      close={() => c.show(false)}
      busy={c.loading}
      className="friends-panel"
    >
      <Tabs<Page> items={tabItems} value={page} disabled={c.loading} change={choosePage} />
      <ErrorNote message={c.error} />
      {message && !c.error && <small role="status">{message}</small>}
      {page === "add" &&
        (!c.enabled ? (
          <>
            <div className="friend-intro">
              <Icon name="friends" size={32} />
              <strong>Играть вместе проще</strong>
              <p>Обменяйтесь личными кодами. Друзья увидят, когда вы в сети, и смогут позвать вас в игру.</p>
              <small>
                Нужен интернет. При прямом соединении друг может увидеть ваш IP-адрес. Добавляйте только знакомых.
              </small>
            </div>
            <button className="primary-button" disabled={c.loading} onClick={() => void c.toggle(true)}>
              {c.loading ? "Подключаем…" : "Подключить друзей"}
            </button>
          </>
        ) : (
          <>
            <div className="friend-row">
              <span className="grow">
                Ваш личный код<small>{c.card ? "Отправьте его другу" : "Ждём подключения к сети…"}</small>
              </span>
              <button
                className="panel-action"
                disabled={!c.card || c.loading}
                onClick={() =>
                  void invoke("plugin:clipboard-manager|write_text", { text: c.card }).then(
                    () => tell("Код скопирован"),
                    () => tell("Не удалось скопировать код"),
                  )
                }
              >
                <Icon name="copy" size={15} />
                Скопировать
              </button>
            </div>
            <label className="friend-add">
              Личный код друга
              <input
                type="text"
                maxLength={92}
                autoComplete="off"
                spellCheck={false}
                value={code}
                placeholder="CF1-…"
                onChange={(e) => type(e.target.value)}
              />
            </label>
            <button
              className="primary-button"
              disabled={c.loading || !code.trim()}
              onClick={() =>
                void c.action("add", code.trim()).then((ok) => {
                  if (ok) {
                    type("");
                    choosePage("list");
                  }
                })
              }
            >
              Добавить друга
            </button>
            <button
              className="room-link"
              disabled={c.loading}
              onClick={() => void c.toggle(false).then(() => tell(""))}
            >
              Отключить статус и приглашения
            </button>
          </>
        ))}
      {page === "list" && (
        <>
          {!sorted.length && (
            <div className="friend-intro">
              <span>Здесь появятся ваши друзья</span>
              <button className="secondary-button" onClick={() => choosePage("add")}>
                {c.enabled ? "Обменяться кодами" : "Подключить друзей"}
              </button>
            </div>
          )}
          {sorted.map((p) => {
            const last = c.history.find((item) => item.nickname === p.nickname);
            const note = p.notice;
            const member = room?.active && room.participants.find((player) => player.nickname === p.nickname);
            const matches = note?.code ? matching(p) : [];
            return (
              <section className="friend-entry" key={p.nickname}>
                <div className="friend-row">
                  <Face name={p.nickname} />
                  <div className="grow">
                    <strong>{p.nickname}</strong>
                    <small>
                      <i className={p.online ? "here" : ""} />
                      {p.online ? "В сети" : "Не в сети"}
                      {last && " · Играли вместе " + timePlayed(last.at).toLowerCase()}
                    </small>
                  </div>
                  {member ? (
                    <small>{member.connected ? "В комнате" : "Приглашён"}</small>
                  ) : canInvite && p.online ? (
                    <button className="panel-action" disabled={c.loading} onClick={() => void request(p, true)}>
                      Пригласить
                    </button>
                  ) : null}
                  <button
                    className="icon-button"
                    disabled={c.loading}
                    aria-label={"Управление · " + p.nickname}
                    onClick={() => confirm(remove === p.nickname ? "" : p.nickname)}
                  >
                    <Icon name="more" size={17} />
                  </button>
                </div>
                {remove === p.nickname && (
                  <div className="friend-row">
                    <button
                      className="danger-button"
                      disabled={c.loading}
                      onClick={() => void c.action("remove", p.nickname).then(() => confirm(""))}
                    >
                      Удалить из друзей
                    </button>
                    <button className="room-link" onClick={() => confirm("")}>
                      Отмена
                    </button>
                  </div>
                )}
                {note && (
                  <div className="friend-invite">
                    <strong>{description(p)}</strong>
                    {note.code && <small>{note.game}</small>}
                    {note.code && !room?.active && matches.length > 1 && (
                      <select
                        aria-label="Сборка для входа"
                        value={matches.find((m) => m.id === choice)?.id ?? matches[0].id}
                        onChange={(e) => choose(e.target.value)}
                      >
                        {matches.map((m) => (
                          <option value={m.id} key={m.id}>
                            {m.displayName}
                          </option>
                        ))}
                      </select>
                    )}
                    <div className="friend-row">
                      {note.code ? (
                        room?.active ? (
                          <small>Сначала выйдите из текущей комнаты.</small>
                        ) : matches.length ? (
                          <button className="primary-button" disabled={c.loading} onClick={() => visit(p)}>
                            Открыть приглашение
                          </button>
                        ) : (
                          <button
                            className="secondary-button"
                            onClick={() => {
                              c.show(false);
                              create();
                            }}
                          >
                            Создать подходящую сборку
                          </button>
                        )
                      ) : (
                        !canInvite && <small>Откройте комнату для друзей, чтобы позвать игрока.</small>
                      )}
                      <button
                        className="room-link"
                        disabled={c.loading}
                        onClick={() => void c.action("dismiss", note.id)}
                      >
                        Отклонить
                      </button>
                    </div>
                  </div>
                )}
              </section>
            );
          })}
        </>
      )}
      {page === "recent" && (
        <>
          {!c.history.length && <p className="panel-note">Здесь появятся комнаты, в которых вы играли вместе.</p>}
          {c.history.map((v) => {
            const pack = packs.find((p) => p.id === v.pack);
            const p = c.friends.find((p) => p.nickname === v.nickname);
            return (
              <div key={v.nickname + v.pack + v.guest} className="friend-row">
                <Face name={v.nickname} />
                <div className="grow">
                  <strong>{v.nickname}</strong>
                  <small>
                    {pack?.displayName ?? "Сборка удалена"} · {timePlayed(v.at)}
                  </small>
                </div>
                {v.guest &&
                  pack &&
                  !room?.active &&
                  (p?.notice?.code ? (
                    <button className="panel-action" onClick={() => choosePage("list")}>
                      Приглашение
                    </button>
                  ) : p?.online ? (
                    <button className="panel-action" disabled={c.loading} onClick={() => void request(p, false)}>
                      Попросить код
                    </button>
                  ) : (
                    <button
                      className="panel-action"
                      onClick={() => {
                        c.show(false);
                        enter(pack, "");
                      }}
                    >
                      Ввести новый код
                    </button>
                  ))}
              </div>
            );
          })}
          {c.history.length > 0 && (
            <button className="room-link" onClick={c.forget}>
              Очистить историю
            </button>
          )}
        </>
      )}
    </Panel>
  );
}
