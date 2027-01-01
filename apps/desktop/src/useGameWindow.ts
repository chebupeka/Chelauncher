import { useEffect, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
function watch(change: () => void) {
  document.addEventListener("visibilitychange", change);
  return () => document.removeEventListener("visibilitychange", change);
}
export function useGameWindow(inGame: boolean) {
  const hidden = useSyncExternalStore(watch, () => document.hidden);
  useEffect(() => {
    // Leave the renderer responsive to Together invitations and queued installs.
    void invoke("webview_memory", { inactive: hidden }).catch(() => {});
  }, [hidden]);
  return inGame && hidden;
}
