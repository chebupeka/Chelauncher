import { useEffect, useState } from "react";
import { launcherApi, loaderName, readError, type Instance } from "./api";
import { Icon } from "./Icon";

/** Last stop before a pack and its worlds leave the disk; Cancel holds the focus so Enter never deletes by accident. */
export function DeleteDialog({ instance, onClose, onDeleted }: { instance: Instance; onClose: () => void; onDeleted: (instance: Instance) => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    function closeOnEscape(event: KeyboardEvent) { if (event.key === "Escape" && !busy) onClose(); }
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [busy, onClose]);

  async function remove() {
    setBusy(true); setError("");
    try { await launcherApi.deleteInstance(instance.id); onDeleted(instance); }
    catch (reason) { setError(readError(reason)); setBusy(false); }
  }
  async function openFolder() {
    try { await launcherApi.openInstanceFolder(instance.id); } catch (reason) { setError(readError(reason)); }
  }

  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget && !busy) onClose(); }}>
    <div className="create-modal delete-dialog" data-glass role="alertdialog" aria-modal="true" aria-labelledby="delete-title" aria-describedby="delete-hint">
      <div className="modal-head"><div><span className="modal-kicker">{loaderName(instance.loader.loaderType).toLocaleUpperCase("ru-RU")} {instance.minecraftVersion}</span><h2 id="delete-title">Удалить «{instance.displayName}»?</h2></div><button className="icon-button" aria-label="Закрыть" disabled={busy} onClick={onClose}><Icon name="close" size={20} /></button></div>
      <p id="delete-hint" className="delete-hint"><Icon name="trash" size={18} />Миры, моды и настройки удалятся навсегда</p>
      {error && <div className="curseforge-error" role="alert">{error}</div>}
      <div className="modal-actions"><button className="secondary-button delete-backup" disabled={busy} onClick={() => void openFolder()}><Icon name="folder" size={16} />Папка сборки</button><button className="secondary-button" disabled={busy} onClick={onClose} autoFocus>Отмена</button><button className="danger-button" disabled={busy} onClick={() => void remove()}><Icon name="trash" size={16} />{busy ? "Удаляем…" : "Удалить"}</button></div>
    </div>
  </div>;
}
