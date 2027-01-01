import { formatSize } from "../DownloadCenter";

export type RoomPlan = { id: string; owner: string; names: string[]; bytes: number; elapsedMs: number };
export function RoomMods({ plan }: { plan: RoomPlan }) {
  return (
    <section className="room-mods">
      <strong>У {plan.owner} другая сборка</strong>
      <div className="room-missing">
        <span>Не хватает модов · {plan.names.length}</span>
        <b>{formatSize(plan.bytes)}</b>
      </div>
      <ul>
        {plan.names.map((name, i) => (
          <li key={i}>{name}</li>
        ))}
      </ul>
      <small>Создадим отдельную сборку с модами комнаты. Ваша останется как есть.</small>
      <small>Устанавливайте моды только от тех, кому доверяете.</small>
    </section>
  );
}

export function ConnectionHelp({ message, internet }: { message: string; internet: boolean }) {
  const tip = /ник|профил/i.test(message)
    ? "Переключите профиль на тот ник, для которого друг создал приглашение."
    : /отозван|просрочен|использован,|время действия/.test(message)
      ? "Попросите новый код. Один код подходит для одного входа."
      : /верси|загрузчик/i.test(message)
        ? "Сравните номер Minecraft и название загрузчика на карточках сборок."
        : /порт/i.test(message)
          ? "Закройте другую комнату или смените порт в настройках."
          : internet
            ? "Проверьте интернет у обоих игроков. У друга комната должна быть открыта для входа через интернет."
            : "Подключитесь к одной домашней сети. В гостевой сети устройства могут не видеть друг друга.";
  return (
    <details className="fold">
      <summary>Как подключиться</summary>
      <div className="fold-body">
        <p>{tip}</p>
      </div>
    </details>
  );
}
