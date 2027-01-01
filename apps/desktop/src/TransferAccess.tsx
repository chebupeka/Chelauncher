import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "./Icon";

export const openTransfers = "chelauncher:open-transfers";

// Modal dialogs make the rail inert. If a job is paused, players still need a
// way to resume it without cancelling the installation or closing this dialog.
export function TransferAccess() {
  const [count, setCount] = useState(0);
  useEffect(() => {
    let active = true,
      timer = 0;
    const update = async () => {
      try {
        if (!document.hidden) {
          const state = await invoke<{ count: number }>("transfer_center");
          if (active) setCount(state?.count || 0);
        }
      } catch {
        /* The job itself reports download failures. */
      }
      if (active) timer = window.setTimeout(update, 1000);
    };
    timer = window.setTimeout(update, 550);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, []);
  return count ? (
    <button
      className="panel-action"
      aria-label="Открыть загрузки"
      title="Открыть загрузки"
      onClick={() => window.dispatchEvent(new Event(openTransfers))}
    >
      <Icon name="download" size={16} /> {count}
    </button>
  ) : null;
}
