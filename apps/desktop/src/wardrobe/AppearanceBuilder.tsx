import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Panel } from "../Panel";
import { SkinViewer } from "../SkinViewer";
import { designId, parameters, designName, palettes, styles, type AppearanceColors } from "./designs";
import { createdSkin } from "./texture";
import type { Appearance } from "./library";

const slots: [AppearanceColors, string][] = [
  ["base", "Одежда"],
  ["accent", "Отделка"],
  ["jeans", "Брюки"],
  ["locks", "Волосы"],
  ["face", "Кожа"],
  ["iris", "Глаза"],
];

export function AppearanceBuilder({
  skin,
  initial,
  close,
  apply,
}: {
  skin: Appearance;
  initial: number;
  close: () => void;
  apply: (skin: Appearance) => void;
}) {
  const [id, setId] = useState(initial);
  const [copied, setCopied] = useState("");
  const choice = parameters(id);
  const draft = useMemo(() => createdSkin(id, skin.model === "SLIM"), [id, skin.model]);
  const change = (value: number) => {
    setId(value);
    setCopied("");
  };
  const copy = async () => {
    try {
      await invoke("plugin:clipboard-manager|write_text", { text: String(id + 1) });
      setCopied("Номер скопирован");
    } catch {
      setCopied("Выделите номер вручную");
    }
  };
  return (
    <Panel
      className="outfit-builder"
      wide
      title="Конструктор образа"
      kicker="Мастерская"
      close={close}
      footer={
        <>
          <button className="panel-action" onClick={() => change(initial)} disabled={initial === id}>
            Сбросить
          </button>
          <button className="panel-action" onClick={close}>
            Отмена
          </button>
          <button
            className="primary-button"
            onClick={() => apply({ ...draft, name: skin.name === designName(initial) ? draft.name : skin.name })}
          >
            Выбрать образ
          </button>
        </>
      }
    >
      <div className="outfit-grid">
        <div className="outfit-controls">
          <label>
            <span>Костюм</span>
            <select
              aria-label="Костюм"
              value={choice.style}
              onChange={(e) => change(designId({ ...choice, style: +e.target.value }))}
            >
              {styles.map((name, i) => (
                <option key={i} value={i}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          {slots.map(([key, title]) => (
            <div key={key} role="group" aria-label={title}>
              <span>{title}</span>
              <div className="outfit-swatches">
                {palettes[key].map((color, index) => {
                  const tone = "#" + color.toString(16).padStart(6, "0");
                  return (
                    <button
                      key={color}
                      title={title + " · " + tone}
                      aria-label={title + " " + (index + 1)}
                      aria-pressed={choice[key] === color}
                      style={{ backgroundColor: tone }}
                      onClick={() => change(designId({ ...choice, [key]: color }))}
                    />
                  );
                })}
              </div>
            </div>
          ))}
          <div role="group" aria-label="Причёска и детали">
            <span>Детали</span>
            <div className="outfit-swatches">
              {Array.from({ length: 8 }, (_, cut) => (
                <button
                  key={cut}
                  aria-label={"Вариант " + (cut + 1)}
                  aria-pressed={choice.cut === cut}
                  title="Причёска и детали головного убора"
                  onClick={() => change(designId({ ...choice, cut }))}
                >
                  {cut + 1}
                </button>
              ))}
            </div>
          </div>
        </div>
        <aside>
          <div className="skin-stage-preview">
            <SkinViewer src={draft.url} slim={skin.model === "SLIM"} scale={6} />
          </div>
          <strong>{draft.name}</strong>
          <small>{skin.model === "SLIM" ? "Slim" : "Classic"} · Потяните, чтобы повернуть</small>
          <button className="panel-action" onClick={() => void copy()}>
            {copied || "Копировать номер"}
          </button>
        </aside>
      </div>
    </Panel>
  );
}
