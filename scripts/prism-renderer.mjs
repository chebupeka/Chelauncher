// Single Vite entry so the flight tests and the exporter use the same decoded
// illustrations as the renderer, including when a WebGL lens is requested.
export * from "../apps/desktop/src/prism/sky.ts";
export { createLens } from "../apps/desktop/src/prism/lens.ts";
