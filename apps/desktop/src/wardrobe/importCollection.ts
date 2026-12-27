import { dataUrl, remember, type SkinRecord } from "./library";
import { readSkinFile } from "./png";

/** Decode just one file at a time. Cancellation keeps completed IndexedDB writes. */
export async function importCollection(
  owner: string,
  files: File[],
  name: string,
  existing: SkinRecord[],
  signal: AbortSignal,
  progress: (n: number) => void,
) {
  const seen = new Set(existing.filter((v) => v.sets.includes(name)).map((v) => v.key));
  let added = 0,
    duplicates = 0,
    invalid = 0;
  let reason = "";
  for (const [i, file] of files.entries()) {
    if (signal.aborted) break;
    if (i % 5 === 0) progress(i + 1);
    let png: Awaited<ReturnType<typeof readSkinFile>>;
    try {
      png = await readSkinFile(file);
    } catch (e) {
      invalid++;
      if (!reason) reason = e instanceof Error ? e.message : "Ошибка чтения файла";
      continue;
    }
    if (signal.aborted) break;
    const skin = { name: file.name.replace(/\.png$/i, ""), url: dataUrl(png.bytes), model: png.model };
    const key = await remember(owner, skin, name, true);
    if (seen.has(key)) duplicates++;
    else {
      added++;
      seen.add(key);
    }
  }
  return (
    (signal.aborted ? "Импорт остановлен. " : "") +
    "Добавлено в «" +
    name +
    "» · " +
    added +
    (duplicates ? " · Повторов " + duplicates : "") +
    (invalid ? " · Пропущено " + invalid + (added ? "" : ". " + reason) : "")
  );
}
