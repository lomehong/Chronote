// 应用图标源图生成器（S0 的临时图标：系统蓝圆角方块 + 白色时钟）。
// 产出 src-tauri/icons/app-icon.png（1024×1024，RGBA），再执行：
//   cd ui && npx tauri icon ../src-tauri/icons/app-icon.png --output ../src-tauri/icons
// 生成各尺寸 PNG 与 icon.ico。最终品牌图标待设计定稿（产品文档 13）。

import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const SIZE = 1024;
const OUT = join(import.meta.dirname, "..", "src-tauri", "icons");
const px = new Float32Array(SIZE * SIZE * 4); // 预乘 alpha 的 RGBA

const clamp01 = (v) => Math.min(1, Math.max(0, v));
const coverage = (sd) => clamp01(0.5 - sd);

function blend(x, y, r, g, b, a) {
  if (a <= 0 || x < 0 || y < 0 || x >= SIZE || y >= SIZE) return;
  const i = (y * SIZE + x) * 4;
  px[i] = r * a + px[i] * (1 - a);
  px[i + 1] = g * a + px[i + 1] * (1 - a);
  px[i + 2] = b * a + px[i + 2] * (1 - a);
  px[i + 3] = a + px[i + 3] * (1 - a);
}

// 圆角矩形的有符号距离（负值在内部）
function sdRoundedRect(x, y, cx, cy, hw, hh, r) {
  const dx = Math.abs(x - cx) - (hw - r);
  const dy = Math.abs(y - cy) - (hh - r);
  const ox = Math.max(dx, 0);
  const oy = Math.max(dy, 0);
  return Math.hypot(ox, oy) + Math.min(Math.max(dx, dy), 0) - r;
}

function sdSegment(x, y, ax, ay, bx, by) {
  const pax = x - ax;
  const pay = y - ay;
  const bax = bx - ax;
  const bay = by - ay;
  const h = clamp01((pax * bax + pay * bay) / (bax * bax + bay * bay));
  return Math.hypot(pax - bax * h, pay - bay * h);
}

const C = SIZE / 2;
const TOP = [74, 168, 255]; // #4aa8ff
const BOTTOM = [5, 110, 232]; // #056ee8

// 1) 圆角方块底（系统蓝竖向渐变）；2) 白色时钟环与指针
const RECT_TOP = 72;
const RECT_SIZE = 880;
for (let y = 0; y < SIZE; y++) {
  const t = clamp01((y - RECT_TOP) / RECT_SIZE);
  const gradR = TOP[0] + (BOTTOM[0] - TOP[0]) * t;
  const gradG = TOP[1] + (BOTTOM[1] - TOP[1]) * t;
  const gradB = TOP[2] + (BOTTOM[2] - TOP[2]) * t;
  for (let x = 0; x < SIZE; x++) {
    const sdRect = sdRoundedRect(x + 0.5, y + 0.5, C, C, RECT_SIZE / 2, RECT_SIZE / 2, 200);
    const aRect = coverage(sdRect);
    if (aRect > 0) blend(x, y, gradR, gradG, gradB, aRect);

    // 顶部内高光（很淡的一条，贴着圆角方块内沿）
    const hl = coverage(sdRect + 3) * coverage(-(y - (RECT_TOP + 120))) * 0.14;
    blend(x, y, 255, 255, 255, hl);

    // 时钟外环：中心 C,C；外半径 252、内半径 190
    const dist = Math.hypot(x + 0.5 - C, y + 0.5 - C);
    const ring = Math.abs(dist - 221) - 31;
    blend(x, y, 255, 255, 255, coverage(ring));

    // 分针（指向上方偏右）与时针（指向约 2 点方向），圆头胶囊
    const minute = sdSegment(x + 0.5, y + 0.5, C, C, C + 16, C - 150) - 23;
    const hour = sdSegment(x + 0.5, y + 0.5, C, C, C + 104, C - 60) - 27;
    blend(x, y, 255, 255, 255, coverage(Math.min(minute, hour)));
    // 中心圆点
    blend(x, y, 255, 255, 255, coverage(dist - 34));
  }
}

// ---------- 写 PNG ----------
const raw = Buffer.alloc(SIZE * (SIZE * 4 + 1));
for (let y = 0; y < SIZE; y++) {
  raw[y * (SIZE * 4 + 1)] = 0;
  for (let x = 0; x < SIZE; x++) {
    const i = (y * SIZE + x) * 4;
    const a = px[i + 3];
    const o = y * (SIZE * 4 + 1) + 1 + x * 4;
    if (a > 0) {
      raw[o] = Math.round(Math.min(255, (px[i] / a) * 255));
      raw[o + 1] = Math.round(Math.min(255, (px[i + 1] / a) * 255));
      raw[o + 2] = Math.round(Math.min(255, (px[i + 2] / a) * 255));
      raw[o + 3] = Math.round(Math.min(1, a) * 255);
    }
  }
}

const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  CRC_TABLE[n] = c >>> 0;
}
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(SIZE, 0);
ihdr.writeUInt32BE(SIZE, 4);
ihdr[8] = 8; // bit depth
ihdr[9] = 6; // RGBA
const png = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  chunk("IHDR", ihdr),
  chunk("IDAT", deflateSync(raw, { level: 9 })),
  chunk("IEND", Buffer.alloc(0)),
]);

mkdirSync(OUT, { recursive: true });
const target = join(OUT, "app-icon.png");
writeFileSync(target, png);
console.log(`已生成 ${target}（${SIZE}×${SIZE}，${(png.length / 1024).toFixed(1)} KB）`);
