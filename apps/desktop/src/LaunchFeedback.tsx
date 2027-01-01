import { Icon } from "./Icon";
import { useEffect, useState } from "react";
import { launcherApi, readError, type Instance, type InstalledMod, type ProcessExit } from "./api";

/** Explains why the game closed with an error and gives quick access to the log. */
export function CrashDialog({
  title,
  exit,
  onClose,
  retry,
  pack,
  openMods,
  onDisabled,
}: {
  title: string;
  exit: ProcessExit;
  onClose: () => void;
  retry?: () => void;
  pack?: Instance;
  openMods: (pack: Instance, query?: string) => void;
  onDisabled: (pack: Instance) => void;
}) {
  const [note, setNote] = useState("");
  const [suspect, setSuspect] = useState<InstalledMod>();
  const [busy, setBusy] = useState(false);
  const diagnosis = exit.diagnosis;
  useEffect(() => {
    let current = true;
    setSuspect(undefined);
    if (pack && diagnosis?.canDisable) {
      void launcherApi
        .modInventory(pack.id)
        .then((rows) => {
          const matches = rows.filter((r) => r.enabled && r.modIds.includes(diagnosis.modId));
          if (current && matches.length === 1)
            setSuspect(pack.managedMods.find((m) => m.enabled && m.filename === matches[0].filename));
        })
        .catch(() => {
          /* Keep the advice available when disk inspection fails. */
        });
    }
    return () => {
      current = false;
    };
  }, [pack, diagnosis]);
  async function disable() {
    if (!pack || !suspect || busy) return;
    setBusy(true);
    try {
      onDisabled(await launcherApi.setModEnabled(pack.id, suspect.id, false));
    } catch (error) {
      setNote(readError(error));
    } finally {
      setBusy(false);
    }
  }
  const tail = exit.logTail ?? [];

  useEffect(() => {
    function closeOnEscape(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  async function openLog() {
    if (!exit.logFile) return;
    try {
      await launcherApi.openLog(exit.logFile);
    } catch (error) {
      setNote(readError(error));
    }
  }
  async function copy() {
    const text = [
      `${title}: код завершения ${exit.code ?? "неизвестен"}`,
      diagnosis?.recommendation ?? exit.crashHint ?? "",
      diagnosis?.evidence,
      ...tail,
    ]
      .filter(Boolean)
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      setNote("Скопировано");
    } catch {
      setNote("Не удалось скопировать");
    }
  }

  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="create-modal crash-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="crash-title"
        aria-describedby="crash-hint"
      >
        <div className="modal-head">
          <div>
            <span className="modal-kicker">{title.toLocaleUpperCase("ru-RU")}</span>
            <h2 id="crash-title">Игра вылетела</h2>
          </div>
          <button className="icon-button" aria-label="Закрыть" onClick={onClose}>
            <Icon name="close" size={18} />
          </button>
        </div>
        <p id="crash-hint" className="crash-hint">
          {diagnosis?.recommendation ??
            exit.crashHint ??
            "Причину пока не удалось определить. Попробуйте запустить игру ещё раз."}
        </p>
        {diagnosis && pack && (
          <section className="crash-diagnosis">
            <div>
              <button className="secondary-button" disabled={busy} onClick={() => openMods(pack)}>
                Моды сборки
              </button>
              {diagnosis.relatedId &&
                !["java", "minecraft", "forge", "neoforge", "fabricloader", "quilt_loader"].includes(
                  diagnosis.relatedId,
                ) && (
                  <button
                    className="secondary-button"
                    disabled={busy}
                    onClick={() => openMods(pack, diagnosis.relatedId!)}
                  >
                    Найти {diagnosis.relatedId}
                  </button>
                )}
              {suspect && (
                <button className="secondary-button" disabled={busy} onClick={() => void disable()}>
                  Отключить {diagnosis.modId}
                </button>
              )}
            </div>
          </section>
        )}
        {retry && (
          <button className="secondary-button retry-vanilla" onClick={retry}>
            Повторить без оптимизаций
          </button>
        )}
        <details className="fold crash-details">
          <summary>Подробности ошибки</summary>
          <div className="fold-body">
            <small>Код завершения · {exit.code ?? "неизвестен"}</small>
            {diagnosis?.evidence && <code>{diagnosis.evidence}</code>}
            {tail.length > 0 && (
              <pre className="crash-log" tabIndex={0} aria-label="Последние строки лога">
                {tail.join("\n")}
              </pre>
            )}
            <div className="panel-row">
              <button className="secondary-button" onClick={() => void copy()}>
                Скопировать
              </button>
              {exit.logFile && (
                <button className="secondary-button" onClick={() => void openLog()}>
                  Открыть лог
                </button>
              )}
            </div>
          </div>
        </details>
        {note && (
          <p className="settings-footnote" role="status">
            {note}
          </p>
        )}
        <div className="modal-actions">
          <button className="primary-button" onClick={onClose} autoFocus>
            Понятно
          </button>
        </div>
      </div>
    </div>
  );
}
