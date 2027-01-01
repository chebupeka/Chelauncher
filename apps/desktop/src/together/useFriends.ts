import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { readError, type Instance, loaderName } from "../api";
import type { Status } from "./RoomAccess";

type Note = { id: string; code?: string | null; game?: string | null };
export type Friend = { nickname: string; online: boolean; notice?: Note | null };
type State = { enabled: boolean; card: string | null; friends: Friend[] };
type Visit = { at: number; nickname: string; pack: string; guest: boolean };
type Change = "add" | "remove" | "dismiss" | "ask" | "invite";
const none: State = { enabled: false, card: null, friends: [] };
export function roomVersion(pack: Instance) {
  return (
    pack.minecraftVersion +
    " / " +
    loaderName(pack.loader.loaderType) +
    (pack.loader.version ? " " + pack.loader.version : "")
  );
}
function historyKey(id: string) {
  return "together.visits.v1." + id;
}
function visits(id: string): Visit[] {
  try {
    const stored = JSON.parse(localStorage.getItem(historyKey(id)) ?? "[]");
    if (Array.isArray(stored))
      return stored
        .filter(
          (v) =>
            v &&
            /^[a-zA-Z0-9_]{3,16}$/.test(v.nickname) &&
            typeof v.pack === "string" &&
            typeof v.guest === "boolean" &&
            Number.isFinite(v.at),
        )
        .slice(0, 20);
  } catch {
    /* The recent list is optional. */
  }
  return [];
}

export function useFriends(
  profileId: string | undefined,
  room: Status | undefined,
  runningId: string | null,
  owner: { current: string },
) {
  const [state, set] = useState<State>(none);
  const [open, show] = useState(false);
  const [loading, busy] = useState(false);
  const [error, warn] = useState("");
  const [history, remember] = useState<Visit[]>([]);
  const recorded = useRef(new Set<string>());
  const generation = useRef(0);
  const current = useRef(profileId);
  const read = useCallback(
    async (command: string, options: Record<string, unknown>, quiet = false) => {
      const turn = ++generation.current;
      if (!quiet) {
        busy(true);
        warn("");
      }
      try {
        const next = await invoke<State>(command, { ...options, profileId: profileId ?? null });
        if (turn === generation.current && current.current === profileId) set(next?.friends ? next : none);
        return turn === generation.current;
      } catch (e) {
        if (!quiet && turn === generation.current) warn(readError(e));
        return false;
      } finally {
        if (!quiet && turn === generation.current) busy(false);
      }
    },
    [profileId],
  );
  useEffect(() => {
    current.current = profileId;
    set(none);
    show(false);
    warn("");
    busy(false);
    recorded.current.clear();
    remember(profileId ? visits(profileId) : []);
    void read("friends_open", { enabled: null });
    return () => {
      ++generation.current;
    };
  }, [profileId, read]);
  useEffect(() => {
    if (!state.enabled || !profileId || loading) return;
    let waiting = false;
    const refresh = async () => {
      if (document.hidden || waiting) return;
      waiting = true;
      await read("friends_status", {}, true);
      waiting = false;
    };
    const timer = setInterval(() => void refresh(), open ? 2000 : 5000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [open, state.enabled, profileId, loading, read]);
  useEffect(() => {
    const pack = room?.instanceId;
    if (!profileId || !pack || room.profileId !== profileId || !room.sessionId) return;
    const guest = room.role === "guest";
    if (guest && (!room.active || !room.ready || pack !== runningId)) return;
    const names = guest ? [{ nickname: owner.current, at: Date.now() }] : (room.visits ?? []);
    const fresh = names.filter((v) => v.nickname && !recorded.current.has(room.sessionId + "." + v.nickname));
    if (!fresh.length) return;
    for (const v of fresh) recorded.current.add(room.sessionId + "." + v.nickname);
    const updated = [
      ...fresh.map((v) => ({ ...v, guest, pack })),
      ...history.filter(
        (v) => !fresh.some((other) => other.nickname === v.nickname) || v.pack !== pack || guest !== v.guest,
      ),
    ]
      .sort((a, b) => b.at - a.at)
      .slice(0, 20);
    remember(updated);
    try {
      localStorage.setItem(historyKey(profileId), JSON.stringify(updated));
    } catch {
      /* optional */
    }
  }, [room, profileId, runningId, owner, history]);
  const action = (action: Change, value: string) =>
    read("friends_action", { action, value, sessionId: room?.sessionId ?? null });
  const toggle = (enabled: boolean) => read("friends_open", { enabled });
  const forget = () => {
    remember([]);
    if (profileId)
      try {
        localStorage.removeItem(historyKey(profileId));
      } catch {
        /* optional */
      }
  };
  const pending = state.friends.find((p) => p.notice);
  return { ...state, pending, open, show, action, toggle, error, loading, history, forget };
}
export type Connections = ReturnType<typeof useFriends>;
