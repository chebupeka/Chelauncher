// The ids also address the corresponding Minecraft textures and JVM setting.
export const themes = {
  A: { name: "Квазар", sky: "quasar", stamp: "quasarOrbit", tunnel: "quasarVortex", dawn: "quasarDawn",
       radius: 45, tilt: .31, route: 1, star: "#a7ffec" },
  B: { name: "Тёплый спектр", sky: "ember", stamp: "emberOrbit", tunnel: "emberVortex", dawn: "emberDawn",
       radius: 143, tilt: -.145, route: 2, star: "#ffd699" },
  C: { name: "Призматическая дуга", sky: "horizon", stamp: "orbit", tunnel: "vortex", dawn: "daybreak",
       radius: 145, tilt: -.295, route: 0, star: "#ffe6b4" },
} as const;
export type Theme = keyof typeof themes;
export const themeIds = Object.keys(themes) as Theme[];
export const defaultTheme = "C";
export function readTheme(value: unknown): Theme {
  return value === "A" || value === "B" ? value : defaultTheme;
}
