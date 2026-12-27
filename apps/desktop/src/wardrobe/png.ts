import type { SkinModel } from "../api";

const signature = [137, 80, 78, 71, 13, 10, 26, 10];
const maxBytes = 1024 * 1024;
const invalid = "Выберите PNG скина Minecraft 64 × 64 или 64 × 32, допускается увеличение до 1024 пикселей по ширине.";

/** Inspect IHDR before asking the browser to allocate the decoded pixels. */
export function skinDimensions(bytes: Uint8Array) {
  if (bytes.length > maxBytes) throw new Error("Размер PNG должен быть не больше 1 МБ.");
  if (bytes.length < 33 || signature.some((v, i) => bytes[i] !== v)) throw new Error(invalid);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(16),
    height = view.getUint32(20);
  if (
    view.getUint32(8) !== 13 ||
    view.getUint32(12) !== 0x49484452 ||
    ![64, 128, 256, 512, 1024].includes(width) ||
    !(height === width || height * 2 === width)
  )
    throw new Error(invalid);
  return { width, height };
}

/** Slim arms leave the outer columns transparent. A legacy skin is always classic. */
export async function detectModel(bytes: Uint8Array<ArrayBuffer>): Promise<SkinModel> {
  const { width, height } = skinDimensions(bytes);
  const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" })).catch(() => {
    throw new Error("Не удалось прочитать PNG скина.");
  });
  try {
    if (bitmap.width !== width || bitmap.height !== height) throw new Error(invalid);
    if (height !== width) return "CLASSIC";
    const unit = width / 64;
    const canvas = document.createElement("canvas");
    canvas.width = 2 * unit;
    canvas.height = 12 * unit;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return "CLASSIC";
    ctx.drawImage(bitmap, -54 * unit, -20 * unit);
    const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
    for (let i = 3; i < data.length; i += 4) if (data[i]) return "CLASSIC";
    return "SLIM";
  } finally {
    bitmap.close();
  }
}

export async function readSkinFile(file: File) {
  if (file.size > maxBytes) throw new Error("Размер PNG должен быть не больше 1 МБ.");
  const bytes = new Uint8Array(await file.arrayBuffer());
  return { bytes, model: await detectModel(bytes) };
}
