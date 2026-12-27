import type { SkinModel } from "../api";

export type Appearance = { url: string; model: SkinModel; name: string; design?: number; credit?: string };
export type SkinRecord = {
  key: string;
  owner: string;
  name: string;
  model: SkinModel;
  sets: string[];
  used: number;
  updated: number;
  design?: number;
  credit?: string;
};
export type SavedSkin = SkinRecord & { url: string };

export function dataUrl(bytes: Uint8Array) {
  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 8192)
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
  return "data:image/png;base64," + btoa(binary);
}
export function pngBytes(url: string) {
  if (!url.startsWith("data:image/png;base64,")) throw new Error("Скин не загружен.");
  return Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0));
}

let connection: Promise<IDBDatabase> | undefined;
function open(): Promise<IDBDatabase> {
  if (!connection)
    connection = new Promise((resolve, reject) => {
      const req = indexedDB.open("chelauncher-wardrobe", 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        const records = db.createObjectStore("records", { keyPath: "key" });
        records.createIndex("owner", "owner");
        db.createObjectStore("pictures");
      };
      req.onsuccess = () => {
        req.result.onversionchange = () => {
          req.result.close();
          connection = undefined;
        };
        resolve(req.result);
      };
      req.onerror = () => {
        connection = undefined;
        reject(req.error);
      };
    });
  return connection;
}
function result<T>(r: IDBRequest<T>): Promise<T> {
  return new Promise((ok, fail) => {
    r.onsuccess = () => ok(r.result);
    r.onerror = () => fail(r.error);
  });
}
function done(tx: IDBTransaction) {
  return new Promise<void>((ok, fail) => {
    tx.oncomplete = () => ok();
    tx.onabort = () => fail(tx.error ?? new Error("Не удалось обновить гардероб."));
  });
}
export async function listSkins(owner: string): Promise<SkinRecord[]> {
  const db = await open();
  return result(db.transaction("records").objectStore("records").index("owner").getAll(owner));
}
export async function readSkin(entry: SkinRecord): Promise<SavedSkin> {
  const db = await open();
  const url = await result(db.transaction("pictures").objectStore("pictures").get(entry.key));
  if (!url) throw new Error("Файл скина отсутствует.");
  return { ...entry, url };
}
export function historyExpiry(records: SkinRecord[]) {
  return records
    .filter((item) => item.used > 0)
    .sort((a, b) => b.used - a.used)
    .slice(60);
}
// Independent metadata store keeps browsing thousands of favourites cheap. Every
// replacement is atomic, including the image itself and history trimming.
export async function remember(
  owner: string,
  skin: Appearance,
  collection?: string,
  preserveTitle = false,
): Promise<string> {
  const png = pngBytes(skin.url);
  if (png.length > 1024 * 1024) throw new Error("Скин должен быть не больше 1 МБ.");
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", png));
  const key = owner + "/" + skin.model + "/" + Array.from(hash, (b) => b.toString(16).padStart(2, "0")).join("");
  const db = await open(),
    tx = db.transaction(["records", "pictures"], "readwrite");
  const records = tx.objectStore("records"),
    pictures = tx.objectStore("pictures");
  const existing: SkinRecord | undefined = await result(records.get(key));
  if (preserveTitle && collection && existing?.sets.includes(collection)) {
    await done(tx);
    return key;
  }
  const sets = new Set(existing?.sets);
  if (collection) sets.add(collection.trim().slice(0, 40) || "Избранное");
  const now = Date.now();
  const value: SkinRecord = {
    key,
    owner,
    sets: Array.from(sets),
    name: ((!collection || preserveTitle) && existing?.name) || skin.name.trim().slice(0, 60) || "Мой скин",
    model: skin.model,
    used: collection ? (existing?.used ?? 0) : now,
    updated: now,
    credit: skin.credit ?? existing?.credit,
    design: skin.design ?? existing?.design,
  };
  records.put(value);
  if (!existing) pictures.put(skin.url, key);
  if (!collection) {
    const all = await result(records.index("owner").getAll(owner));
    for (const entry of historyExpiry(all)) {
      if (entry.sets.length) records.put({ ...entry, used: 0 });
      else {
        records.delete(entry.key);
        pictures.delete(entry.key);
      }
    }
  }
  await done(tx);
  return key;
}
export async function removeEntry(entry: SkinRecord, collection?: string) {
  const db = await open(),
    tx = db.transaction(["records", "pictures"], "readwrite");
  const store = tx.objectStore("records");
  const latest: SkinRecord | undefined = await result(store.get(entry.key));
  if (latest) {
    const next = collection ? { ...latest, sets: latest.sets.filter((s) => s !== collection) } : { ...latest, used: 0 };
    if (next.sets.length || next.used) store.put(next);
    else {
      store.delete(entry.key);
      tx.objectStore("pictures").delete(entry.key);
    }
  }
  await done(tx);
}

export async function recordProfileSkin(owner: string, png: number[] | null, model: SkinModel, name: string) {
  if (png) await remember(owner, { url: dataUrl(new Uint8Array(png)), model, name });
}
