import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "../Icon";
import { NetworkPicker, type LanChoice } from "./NetworkPicker";
import type { Action, Status } from "./RoomAccess";

export function InternetHint() {
  return (
    <p className="room-hint">
      Вход по коду без VPN и проброса портов. Together соединяет игроков напрямую или через ретранслятор iroh.
      Приглашайте только знакомых — при поиске прямого маршрута игроки могут узнать IP-адреса друг друга.
    </p>
  );
}

export function useSharing({ status, busy, action }: { status: Status; busy: boolean; action: Action }) {
  const [choices, setChoices] = useState<LanChoice[]>();
  const shared = status.lan || status.internet;
  const [internet, setInternet] = useState(true);
  const [address, setAddress] = useState("");
  const [confirm, setConfirm] = useState(false);
  const close = () => {
    setChoices(undefined);
    setInternet(true);
    setAddress("");
    setConfirm(false);
  };
  function access(next: string | null, online = false) {
    void action(async () => {
      await invoke("share_together", { sessionId: status.sessionId, address: next, internet: online });
      close();
    });
  }
  function toggle() {
    if (confirm || choices) {
      close();
      return;
    }
    if (shared) {
      if (status.participants.length) setConfirm(true);
      else access(null);
    } else {
      void action(async () => {
        const list = await invoke<LanChoice[]>("together_networks");
        setChoices(list);
        setAddress(list[0]?.address ?? "");
      });
    }
  }
  const button = (
    <button className="room-link" disabled={busy} onClick={toggle}>
      {confirm || choices || status.internet === "opening" ? "Отмена" : shared ? "Закрыть вход" : "Позвать друзей"}
    </button>
  );
  const prompt =
    status.internet === "opening" ? (
      <p className="room-hint" role="status">
        Открываем вход через интернет… Можно уже войти в игру.
      </p>
    ) : confirm && shared ? (
      <div className="panel-row">
        <span className="grow">Отключить гостей и отменить все коды?</span>
        <button className="panel-action room-revoke" disabled={busy} onClick={() => access(null)}>
          Да, закрыть вход
        </button>
      </div>
    ) : choices && !shared ? (
      <div className="room-fields">
        <div className="room-choices" role="group" aria-label="Как пригласить друзей">
          <button aria-pressed={internet} disabled={busy} onClick={() => setInternet(true)}>
            <Icon name="globe" /> Через интернет
          </button>
          <button aria-pressed={!internet} disabled={busy || !choices.length} onClick={() => setInternet(false)}>
            <Icon name="lan" /> Локальная сеть
          </button>
        </div>
        {internet ? <InternetHint /> : <p className="room-hint">Друзья смогут войти из той же домашней сети.</p>}
        {!internet && choices.length > 1 && (
          <details className="fold">
            <summary>Выбрать сеть</summary>
            <div className="fold-body">
              <NetworkPicker
                label="Сеть для друзей"
                choices={choices}
                active={address}
                disabled={busy}
                onChange={setAddress}
              />
            </div>
          </details>
        )}
        <button className="panel-action" disabled={busy} onClick={() => access(internet ? null : address, internet)}>
          Открыть вход по коду
        </button>
      </div>
    ) : null;
  return { button, prompt };
}
