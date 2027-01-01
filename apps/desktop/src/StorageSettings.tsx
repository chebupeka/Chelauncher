import { Updates } from "./Updates";
import { Storage } from "./Storage";
import { useState } from "react";
import type { Instance } from "./api";
import { WorldCopies } from "./WorldCopies";
import { Icon } from "./Icon";
import "./styles/management.css";
export function StorageSettings({ packs, selected }: { packs: Instance[]; selected?: string }) {
  const [view, set] = useState<"worlds" | "storage" | "updates">();
  const close = () => set(undefined);
  return (
    <>
      <section className="settings-card manage-settings">
        <h2>Игра и лаунчер</h2>
        <div className="manage-links">
          <button onClick={() => set("worlds")}>
            <Icon name="layers" />
            Миры и копии
            <Icon name="chevron" size={14} />
          </button>
          <button onClick={() => set("storage")}>
            <Icon name="folder" />
            Место на диске
            <Icon name="chevron" size={14} />
          </button>
          <button onClick={() => set("updates")}>
            <Icon name="download" />
            Обновления
            <Icon name="chevron" size={14} />
          </button>
        </div>
      </section>
      {view === "updates" && <Updates close={close} />}
      {view === "storage" && <Storage close={close} />}
      {view === "worlds" && <WorldCopies packs={packs} initialId={selected} close={close} />}
    </>
  );
}
