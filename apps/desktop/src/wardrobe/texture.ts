import { invoke } from "@tauri-apps/api/core";
import { designName, designPixels } from "./designs";
import { detectModel } from "./png";
import { dataUrl, type Appearance } from "./library";

export function canvasOf(width: number, height: number) {
  const el = document.createElement("canvas");
  el.width = width;
  el.height = height;
  const ctx = el.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("Редактор недоступен.");
  ctx.imageSmoothingEnabled = false;
  return ctx;
}
export function createdSkin(design: number, slim = false): Appearance {
  const ctx = canvasOf(64, 64);
  ctx.putImageData(new ImageData(designPixels(design, slim), 64, 64), 0, 0);
  return { design, url: ctx.canvas.toDataURL(), model: slim ? "SLIM" : "CLASSIC", name: designName(design) };
}
export type MineSkin = { uuid: string; name: string | null; texture: string };
export type Page = { skins: MineSkin[]; next: string | null };
export const browse = (after: string | null | undefined, filter: string) =>
  invoke<Page>("wardrobe_page", { after: after ?? null, filter: filter || null });
const textures = new Map<string, Promise<{ url: string; model: Appearance["model"] }>>();
export function loadTexture(skin: MineSkin): Promise<Appearance> {
  const key = skin.texture;
  let task = textures.get(key);
  if (!task) {
    if (textures.size >= 96) textures.delete(textures.keys().next().value!);
    task = invoke<ArrayBuffer>("wardrobe_texture", { texture: key })
      .then(async (bytes) => {
        const png = new Uint8Array(bytes);
        return { url: dataUrl(png), model: await detectModel(png) };
      })
      .catch((error) => {
        textures.delete(key);
        throw error;
      });
    textures.set(key, task);
  }
  return task.then((data) => ({
    ...data,
    name: skin.name?.trim() || "MineSkin " + skin.uuid.slice(0, 8),
    credit: skin.uuid,
  }));
}
export async function readImage(url: string) {
  const image = new Image();
  image.src = url;
  await image.decode();
  if (![64, 128, 256, 512, 1024].includes(image.width) || ![image.width, image.width / 2].includes(image.height))
    throw new Error("Нужна текстура скина Minecraft 64×64 или 64×32.");
  return image;
}
export async function frontTexture(skin: Appearance) {
  const image = await readImage(skin.url);
  const c = canvasOf(16, 32);
  const k = image.width / 64,
    arm = skin.model === "SLIM" ? 3 : 4,
    legacy = image.height < image.width;
  function part(x: number, y: number, w: number, h: number, u: number, v: number, mirror = false) {
    c.save();
    if (mirror) {
      c.translate(x * 2 + w, 0);
      c.scale(-1, 1);
    }
    c.drawImage(image, u * k, v * k, w * k, h * k, x, y, w, h);
    c.restore();
  }
  part(4, 0, 8, 8, 8, 8);
  part(4, 8, 8, 12, 20, 20);
  part(4 - arm, 8, arm, 12, 44, 20);
  part(12, 8, arm, 12, legacy ? 44 : 36, legacy ? 20 : 52, legacy);
  part(4, 20, 4, 12, 4, 20);
  part(8, 20, 4, 12, legacy ? 4 : 20, legacy ? 20 : 52, legacy);
  part(4, 0, 8, 8, 40, 8);
  if (!legacy) {
    part(4, 8, 8, 12, 20, 36);
    part(4 - arm, 8, arm, 12, 44, 36);
    part(12, 8, arm, 12, 52, 52);
    part(4, 20, 4, 12, 4, 36);
    part(8, 20, 4, 12, 4, 52);
  }
  return c.canvas.toDataURL();
}
