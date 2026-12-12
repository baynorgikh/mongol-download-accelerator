// Extension icon (PNG) үүсгэгч — гадны сангүй. node scripts/make-icons.mjs
import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => { let c = 0xffffffff; for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const chunk = (type, data) => {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
};
// Аянга (bolt) хэлбэр, 0..1 координатаар
const bolt = [[0.56, 0.12], [0.26, 0.56], [0.48, 0.56], [0.42, 0.88], [0.74, 0.42], [0.52, 0.42], [0.60, 0.12]];
const inPoly = (x, y, p) => { let r = false; for (let i = 0, j = p.length - 1; i < p.length; j = i++) { const [xi, yi] = p[i], [xj, yj] = p[j]; if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) r = !r; } return r; };

function png(size) {
  const raw = Buffer.alloc((size * 4 + 1) * size);
  const S = 4; // supersampling
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    for (let x = 0; x < size; x++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < S; sy++) for (let sx = 0; sx < S; sx++) {
        const u = (x + (sx + 0.5) / S) / size, v = (y + (sy + 0.5) / S) / size;
        const rad = 0.22, dx = Math.max(rad - u, 0, u - (1 - rad)), dy = Math.max(rad - v, 0, v - (1 - rad));
        if (dx * dx + dy * dy > rad * rad) continue;
        a += 255;
        if (inPoly(u, v, bolt)) { r += 255; g += 255; b += 255; }
        else { const t = (u + v) / 2; r += 61 + (34 - 61) * t; g += 139 + (195 - 139) * t; b += 253 + (166 - 253) * t; }
      }
      const n = S * S, o = y * (size * 4 + 1) + 1 + x * 4;
      const al = a / n;
      raw[o] = al ? Math.round(r / (a / 255)) : 0; raw[o + 1] = al ? Math.round(g / (a / 255)) : 0;
      raw[o + 2] = al ? Math.round(b / (a / 255)) : 0; raw[o + 3] = Math.round(al);
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0); ihdr.writeUInt32BE(size, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

const out = process.argv[2] ?? "public/icons";
mkdirSync(out, { recursive: true });
for (const s of (process.argv[3] ?? "16,32,48,128").split(",").map(Number)) writeFileSync(`${out}/${s}.png`, png(s));
console.log("icons →", out);
