import a from "../assets/prism/disk-a.bin?url&inline";
import b from "../assets/prism/disk-b.bin?url&inline";
import c from "../assets/prism/disk-c.bin?url&inline";
import { floats } from "./disk";
import { type Theme } from "./theme";

const data={A:a,B:b,C:c};
function decode(theme: Theme) {
  const url=data[theme];
  const text=atob(url.slice(url.indexOf(",")+1));
  const bytes=new Uint8Array(text.length);
  for(let i=0;i<text.length;i++) bytes[i]=text.charCodeAt(i);
  const buffer=bytes.buffer;
  const header=new DataView(buffer);
  if (header.getUint32(0)!==0x434c4f31) throw new Error("Missing orbital data");
  const clock=header.getFloat32(4,true);
  const vertices=header.getUint32(8,true), indices=header.getUint32(12,true);
  const count=header.getUint32(16,true), steps=header.getUint32(20,true);
  const pts=new Float32Array(buffer,24,vertices*floats);
  const faces=new Uint16Array(buffer,24+pts.byteLength,indices);
  const start=24+pts.byteLength+faces.byteLength;
  const tracks=Array.from({ length:count },(_,i)=>{
    const at=start+i*(steps*3+1)*4;
    return {
      rate:header.getFloat32(at,true),
      track:new Float32Array(buffer,at+4,steps*3),
    };
  });
  return { pts,faces,clock,tracks };
}

// A single, immutable view of the same mesh that the client reads. There
// is no numerical integration or new vertex allocation during playback.
const models: Partial<Record<Theme,ReturnType<typeof decode>>>={};
export function diskData(theme: Theme) {
  return models[theme] ??= decode(theme);
}
