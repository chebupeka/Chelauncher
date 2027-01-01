import { useEffect, useState } from "react";
import { launcherApi } from "./api";

/** Offline, the network is asked again soon so the full lists return quickly; online, now and then. */
const offlineRecheckMs = 15_000;
const onlineRecheckMs = 60_000;

/**
 * Online unless Windows reports no network or none of the download services answers,
 * which also catches a router that is up while the internet behind it is not.
 */
export function checkingStartup() {
  return "__CHELAUNCHER_CHECK__" in window;
}
export function useOnline() {
  const [online, setOnline] = useState(() => !checkingStartup() && navigator.onLine);
  useEffect(() => {
    if (checkingStartup()) return;
    let active = true;
    let timer = 0;
    let latest = 0;
    async function check() {
      if (document.hidden) return;
      const run = ++latest;
      window.clearTimeout(timer);
      let reachable = navigator.onLine;
      // Outside the desktop app (UI preview) there is no probe; the browser's answer stands.
      if (reachable) reachable = await launcherApi.checkConnection().catch(() => true);
      if (!active || run !== latest) return;
      setOnline(reachable);
      timer = window.setTimeout(() => void check(), reachable ? onlineRecheckMs : offlineRecheckMs);
    }
    function lost() {
      ++latest;
      window.clearTimeout(timer);
      setOnline(false);
      timer = window.setTimeout(() => void check(), offlineRecheckMs);
    }
    // The launcher hides while the game runs; coming back is a good moment to look again.
    function shown() {
      if (!document.hidden) void check();
      else {
        ++latest;
        window.clearTimeout(timer);
      }
    }
    const recheck = () => void check();
    window.addEventListener("offline", lost);
    window.addEventListener("online", recheck);
    document.addEventListener("visibilitychange", shown);
    void check();
    return () => {
      active = false;
      window.clearTimeout(timer);
      window.removeEventListener("offline", lost);
      window.removeEventListener("online", recheck);
      document.removeEventListener("visibilitychange", shown);
    };
  }, []);
  return online;
}
