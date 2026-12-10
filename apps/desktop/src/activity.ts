import { useSyncExternalStore } from "react";

/* Per-account activity on this computer: the daily visit streak and the time spent in the game. */
export type Activity = { days: string[]; streak: number; best: number; launches: number; playedMs: number; last?: { title: string; at: string } };

const empty: Activity = { days: [], streak: 0, best: 0, launches: 0, playedMs: 0 };
const cache = new Map<string, Activity>();
const listeners = new Set<() => void>();
const storageKey = (profileId: string) => `chelauncher.activity.${profileId}`;
function subscribe(listener: () => void) { listeners.add(listener); return () => { listeners.delete(listener); }; }

/** A local calendar day as YYYY-MM-DD, so the streak follows the player's own midnight. */
export function dayKey(date = new Date()) {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}
export function shiftDay(day: string, delta: number) {
  const date = new Date(`${day}T12:00:00`);
  date.setDate(date.getDate() + delta);
  return dayKey(date);
}

export function readActivity(profileId: string): Activity {
  const cached = cache.get(profileId);
  if (cached) return cached;
  let value = empty;
  try {
    const stored = localStorage.getItem(storageKey(profileId));
    if (stored) value = { ...empty, ...JSON.parse(stored) };
  } catch { /* Corrupt or blocked storage starts the account afresh. */ }
  cache.set(profileId, value);
  return value;
}

function write(profileId: string, value: Activity) {
  cache.set(profileId, value);
  try { localStorage.setItem(storageKey(profileId), JSON.stringify(value)); }
  catch { /* The numbers still update until restart. */ }
  listeners.forEach(listener => listener());
}

/** Counts today for the account; a missed day starts the streak over. */
export function markVisit(profileId: string, today = dayKey()) {
  const current = readActivity(profileId);
  const last = current.days[current.days.length - 1];
  if (last === today) return;
  const streak = last === shiftDay(today, -1) ? current.streak + 1 : 1;
  write(profileId, { ...current, days: [...current.days, today].slice(-28), streak, best: Math.max(current.best, streak) });
}

export function recordSession(profileId: string, title: string, playedMs: number) {
  const current = readActivity(profileId);
  write(profileId, { ...current, launches: current.launches + 1, playedMs: current.playedMs + Math.max(0, playedMs), last: { title, at: new Date().toISOString() } });
}

/** The streak survives until the end of the day after the last visit. */
export function liveStreak(activity: Activity, today = dayKey()) {
  const last = activity.days[activity.days.length - 1];
  return last === today || last === shiftDay(today, -1) ? activity.streak : 0;
}

export function useActivity(profileId: string) {
  return useSyncExternalStore(subscribe, () => readActivity(profileId));
}
