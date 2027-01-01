// Bake the observer-space trajectories once for both the JVM and the webview.
// Node 24, from the project root: node scripts/bake-prism-disk.mjs [--check]
import fs from "node:fs";
import { endianness } from "node:os";
import { diskClock, diskMesh, floats, orbitPath } from "../apps/desktop/src/prism/disk.ts";
import { themeIds } from "../apps/desktop/src/prism/theme.ts";

if (endianness()!=="LE") throw new Error("The disk generator expects a little-endian host");
const base=new URL("../apps/desktop/src/assets/prism/",import.meta.url);
for (const theme of themeIds) {
  const {pts,faces}=diskMesh(theme);
  const routes=[6.22,7,8.4,10.7,13.4,16,19,23.1,26.6,28.8];
  const tracks=routes.flatMap(r=>[orbitPath(theme,r),orbitPath(theme,r,true)]);
  const header=Buffer.alloc(24);
  header.write("CLO1");
  header.writeFloatLE(diskClock(theme),4);
  header.writeUInt32LE(pts.length/floats,8);
  header.writeUInt32LE(faces.length,12);
  header.writeUInt32LE(tracks.length,16);
  header.writeUInt32LE(tracks[0].track.length/3,20);
  const parts=[header, Buffer.from(pts.buffer), Buffer.from(faces.buffer)];
  for (const {rate,track} of tracks) {
    const speed=Buffer.alloc(4);
    speed.writeFloatLE(rate);
    parts.push(speed,Buffer.from(track.buffer));
  }
  const bytes=Buffer.concat(parts);
  const file=new URL("disk-"+theme.toLowerCase()+".bin",base);
  if (process.argv.includes("--check")) {
    if(!fs.readFileSync(file).equals(bytes)) throw new Error("Stale ray data for "+theme);
  } else fs.writeFileSync(file,bytes);
  console.log(theme,pts.length/floats,"vertices",faces.length/3,"triangles",tracks.length,"tracks",bytes.length,"bytes");
}
