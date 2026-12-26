import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..", "..", "..");
const svgPath = path.join(rootDir, "assets", "brand", "pulse-icon.svg");
const brandDir = path.join(rootDir, "assets", "brand");
const tauriIconsDir = path.join(__dirname, "..", "src-tauri", "icons");

fs.mkdirSync(tauriIconsDir, { recursive: true });
const svgData = fs.readFileSync(svgPath);

function renderPng(size) {
  const resvg = new Resvg(svgData, {
    fitTo: { mode: "width", value: size },
  });
  return resvg.render().asPng();
}

// Build multi-resolution Windows ICO (16, 24, 32, 48, 64, 128, 256) using PNG-in-ICO.
function buildIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0); // reserved
  header.writeUInt16LE(1, 2); // type: ICO
  header.writeUInt16LE(entries.length, 4);

  const dirEntries = [];
  let offset = 6 + entries.length * 16;

  for (const { size, png } of entries) {
    const entry = Buffer.alloc(16);
    entry.writeUInt8(size >= 256 ? 0 : size, 0);
    entry.writeUInt8(size >= 256 ? 0 : size, 1);
    entry.writeUInt8(0, 2); // color palette
    entry.writeUInt8(0, 3); // reserved
    entry.writeUInt16LE(1, 4); // planes
    entry.writeUInt16LE(32, 6); // bpp
    entry.writeUInt32LE(png.length, 8);
    entry.writeUInt32LE(offset, 12);
    dirEntries.push(entry);
    offset += png.length;
  }

  return Buffer.concat([header, ...dirEntries, ...entries.map((e) => e.png)]);
}

const icoSizes = [16, 24, 32, 48, 64, 128, 256];
const entries = icoSizes.map((size) => ({ size, png: renderPng(size) }));
const icoBuffer = buildIco(entries);

fs.writeFileSync(path.join(brandDir, "pulse-icon.ico"), icoBuffer);
fs.writeFileSync(path.join(tauriIconsDir, "icon.ico"), icoBuffer);
fs.writeFileSync(path.join(tauriIconsDir, "32x32.png"), renderPng(32));
fs.writeFileSync(path.join(tauriIconsDir, "128x128.png"), renderPng(128));
fs.writeFileSync(path.join(tauriIconsDir, "128x128@2x.png"), renderPng(256));
fs.writeFileSync(path.join(tauriIconsDir, "icon.png"), renderPng(256));

console.log("Generated pulse-icon.ico (16..256) and Tauri PNG icons.");
