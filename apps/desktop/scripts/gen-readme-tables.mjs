import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(__dirname, "..", "..", "..", "assets", "readme");
fs.mkdirSync(outDir, { recursive: true });

function savePng(svgString, filename) {
  const resvg = new Resvg(Buffer.from(svgString, "utf8"), {
    fitTo: { mode: "width", value: 1600 },
    font: { loadSystemFonts: true },
  });
  const png = resvg.render().asPng();
  const dest = path.join(outDir, filename);
  fs.writeFileSync(dest, png);
  console.log(`Generated ${dest} (${(png.length / 1024).toFixed(1)} KB)`);
}

// 1. Global Hotkeys & Controls (replaces Hotkeys table)
const hotkeysSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 680" width="1600" height="680" fill="none">
  <defs>
    <linearGradient id="hbg" x1="0" y1="0" x2="1600" y2="680" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B0D14"/>
      <stop offset="100%" stop-color="#111626"/>
    </linearGradient>
    <linearGradient id="hgrad" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#7C5CFF"/>
      <stop offset="100%" stop-color="#22D3EE"/>
    </linearGradient>
  </defs>
  <rect width="1600" height="680" rx="24" fill="url(#hbg)"/>
  <rect x="2" y="2" width="1596" height="676" rx="22" stroke="#2A3148" stroke-width="2"/>

  <text x="64" y="78" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="700" letter-spacing="3" fill="#22D3EE">NATIVE WIN32 REGISTERHOTKEY • SYSTEM-WIDE</text>
  <text x="64" y="128" font-family="Segoe UI, Arial, sans-serif" font-size="42" font-weight="700" fill="#F4F6FB">Global Hotkeys &amp; Controls</text>
  <text x="64" y="162" font-family="Segoe UI, Arial, sans-serif" font-size="17" fill="#9AA3BA">Works in fullscreen games and while minimized to the System Tray — customizable in Settings → Hotkeys</text>

  <!-- 4 Hotkey Cards -->
  <rect x="64" y="200" width="352" height="190" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="92" y="228" width="136" height="44" rx="10" fill="#1D2335" stroke="url(#hgrad)" stroke-width="2"/>
  <text x="160" y="257" text-anchor="middle" font-family="Consolas, Segoe UI, monospace" font-size="20" font-weight="700" fill="#F4F6FB">Alt + F9</text>
  <text x="92" y="314" font-family="Segoe UI, Arial, sans-serif" font-size="20" font-weight="700" fill="#F4F6FB">Start / Stop Record</text>
  <text x="92" y="344" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Auto-flashes floating overlay</text>
  <text x="92" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#FF4D6A">● Supports Pause / Resume</text>

  <rect x="438" y="200" width="352" height="190" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="466" y="228" width="148" height="44" rx="10" fill="#1D2335" stroke="url(#hgrad)" stroke-width="2"/>
  <text x="540" y="257" text-anchor="middle" font-family="Consolas, Segoe UI, monospace" font-size="20" font-weight="700" fill="#F4F6FB">Alt + F10</text>
  <text x="466" y="314" font-family="Segoe UI, Arial, sans-serif" font-size="20" font-weight="700" fill="#F4F6FB">Save Instant Replay</text>
  <text x="466" y="344" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Saves 30s–20m GOP RAM ring</text>
  <text x="466" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#34D399">● Zero disk wear while armed</text>

  <rect x="812" y="200" width="352" height="190" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="840" y="228" width="136" height="44" rx="10" fill="#1D2335" stroke="url(#hgrad)" stroke-width="2"/>
  <text x="908" y="257" text-anchor="middle" font-family="Consolas, Segoe UI, monospace" font-size="20" font-weight="700" fill="#F4F6FB">Alt + F1</text>
  <text x="840" y="314" font-family="Segoe UI, Arial, sans-serif" font-size="20" font-weight="700" fill="#F4F6FB">Instant Screenshot</text>
  <text x="840" y="344" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Lossless PNG from WGC target</text>
  <text x="840" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#22D3EE">● Appears live in Gallery</text>

  <rect x="1186" y="200" width="350" height="190" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="1214" y="228" width="124" height="44" rx="10" fill="#1D2335" stroke="url(#hgrad)" stroke-width="2"/>
  <text x="1276" y="257" text-anchor="middle" font-family="Consolas, Segoe UI, monospace" font-size="20" font-weight="700" fill="#F4F6FB">Alt + Z</text>
  <text x="1214" y="314" font-family="Segoe UI, Arial, sans-serif" font-size="20" font-weight="700" fill="#F4F6FB">Toggle Overlay</text>
  <text x="1214" y="344" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Draggable, resizable, compact</text>
  <text x="1214" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#7C5CFF">● 4 screen corner presets</text>

  <!-- Bottom Feature Strip -->
  <rect x="64" y="424" width="1472" height="200" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>

  <text x="104" y="476" font-family="Segoe UI, Arial, sans-serif" font-size="18" font-weight="700" fill="#F4F6FB">In-App Video &amp; Screenshot Gallery</text>
  <text x="104" y="506" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Live thumbnails, built-in player, rename &amp; delete</text>

  <text x="104" y="564" font-family="Segoe UI, Arial, sans-serif" font-size="18" font-weight="700" fill="#F4F6FB">Close-to-Tray Background Mode</text>
  <text x="104" y="594" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">× minimizes to Tray: Open • Record • Pause • Save Replay • Exit</text>

  <line x1="800" y1="454" x2="800" y2="596" stroke="#2A3148" stroke-width="2"/>

  <text x="844" y="476" font-family="Segoe UI, Arial, sans-serif" font-size="18" font-weight="700" fill="#F4F6FB">Flexible Capture Sources</text>
  <text x="844" y="506" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Full Screen, specific Display, or any open Window (WGC)</text>

  <text x="844" y="564" font-family="Segoe UI, Arial, sans-serif" font-size="18" font-weight="700" fill="#F4F6FB">Native Folder Pickers &amp; 120 FPS Pacing</text>
  <text x="844" y="594" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">1 ms Windows timer resolution + QPC scheduler + NVENC P1</text>
</svg>`;

// 2. Verified Hardware Telemetry (replaces Telemetry table)
const telemetrySvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 540" width="1600" height="540" fill="none">
  <defs>
    <linearGradient id="tbg" x1="0" y1="0" x2="1600" y2="540" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B0D14"/>
      <stop offset="100%" stop-color="#111626"/>
    </linearGradient>
  </defs>
  <rect width="1600" height="540" rx="24" fill="url(#tbg)"/>
  <rect x="2" y="2" width="1596" height="536" rx="22" stroke="#2A3148" stroke-width="2"/>

  <text x="64" y="76" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="700" letter-spacing="3" fill="#34D399">MEASURED ON NVIDIA GEFORCE RTX 4050 LAPTOP GPU (OPTIMUS HYBRID)</text>
  <text x="64" y="126" font-family="Segoe UI, Arial, sans-serif" font-size="42" font-weight="700" fill="#F4F6FB">Verified Hardware Telemetry</text>
  <text x="64" y="160" font-family="Segoe UI, Arial, sans-serif" font-size="17" fill="#9AA3BA">1920×1080 @ 60–120 FPS release build • Validated with ffprobe &amp; 10-minute drift simulation tests</text>

  <!-- 5 Metric Cards -->
  <rect x="64" y="200" width="280" height="276" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="92" y="246" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#9AA3BA">NVENC CPU→GPU COPY</text>
  <text x="92" y="324" font-family="Segoe UI, Arial, sans-serif" font-size="46" font-weight="700" fill="#34D399">0 Bytes</text>
  <text x="92" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#CBD5E1">host_bytes = 0</text>
  <text x="92" y="438" font-family="Segoe UI, Arial, sans-serif" font-size="13" font-weight="700" fill="#34D399">TARGET: 0 (ZERO-COPY) ✓</text>

  <rect x="362" y="200" width="280" height="276" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="390" y="246" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#9AA3BA">D3D11 GPU RING</text>
  <text x="390" y="324" font-family="Segoe UI, Arial, sans-serif" font-size="46" font-weight="700" fill="#22D3EE">4–6 Slots</text>
  <text x="390" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#CBD5E1">Registered once on GPU</text>
  <text x="390" y="438" font-family="Segoe UI, Arial, sans-serif" font-size="13" font-weight="700" fill="#34D399">TARGET: BOUNDED ✓</text>

  <rect x="660" y="200" width="280" height="276" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="688" y="246" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#9AA3BA">10s LIVE A/V DELTA</text>
  <text x="688" y="324" font-family="Segoe UI, Arial, sans-serif" font-size="46" font-weight="700" fill="#7C5CFF">20.79 ms</text>
  <text x="688" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#CBD5E1">Within 1 AAC frame</text>
  <text x="688" y="438" font-family="Segoe UI, Arial, sans-serif" font-size="13" font-weight="700" fill="#34D399">TARGET: &lt; 40.00 ms ✓</text>

  <rect x="958" y="200" width="280" height="276" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="986" y="246" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#9AA3BA">10-MIN SKEW TEST</text>
  <text x="986" y="324" font-family="Segoe UI, Arial, sans-serif" font-size="46" font-weight="700" fill="#22D3EE">&lt; 22 ms</text>
  <text x="986" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#CBD5E1">Silence + +2083 ppm skew</text>
  <text x="986" y="438" font-family="Segoe UI, Arial, sans-serif" font-size="13" font-weight="700" fill="#34D399">TARGET: &lt; 40.00 ms ✓</text>

  <rect x="1256" y="200" width="280" height="276" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="1284" y="246" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#9AA3BA">FFPROBE OUTPUT</text>
  <text x="1284" y="318" font-family="Segoe UI, Arial, sans-serif" font-size="32" font-weight="700" fill="#F4F6FB">H.264 High</text>
  <text x="1284" y="358" font-family="Segoe UI, Arial, sans-serif" font-size="20" font-weight="600" fill="#9AA3BA">+ AAC-LC 48kHz</text>
  <text x="1284" y="438" font-family="Segoe UI, Arial, sans-serif" font-size="13" font-weight="700" fill="#34D399">VALID ISO-BMFF MP4 ✓</text>
</svg>`;

// 3. Design System Palette & Typography (replaces Design System table)
const designSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 500" width="1600" height="500" fill="none">
  <defs>
    <linearGradient id="dbg" x1="0" y1="0" x2="1600" y2="500" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B0D14"/>
      <stop offset="100%" stop-color="#111626"/>
    </linearGradient>
    <linearGradient id="dgrad" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#7C5CFF"/>
      <stop offset="100%" stop-color="#22D3EE"/>
    </linearGradient>
  </defs>
  <rect width="1600" height="500" rx="24" fill="url(#dbg)"/>
  <rect x="2" y="2" width="1596" height="496" rx="22" stroke="#2A3148" stroke-width="2"/>

  <text x="64" y="76" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="700" letter-spacing="3" fill="#7C5CFF">NVIDIA APP-INSPIRED DARK &amp; LIGHT GLASS TOKENS</text>
  <text x="64" y="126" font-family="Segoe UI, Arial, sans-serif" font-size="42" font-weight="700" fill="#F4F6FB">Design System</text>
  <text x="64" y="160" font-family="Segoe UI, Arial, sans-serif" font-size="17" fill="#9AA3BA">8 px spacing grid • 14 px card radius • 150–200 ms transitions • Locally bundled Sora &amp; Inter fonts</text>

  <!-- Swatch Row -->
  <rect x="64" y="204" width="224" height="232" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="84" y="224" width="184" height="104" rx="12" fill="#0B0D14" stroke="#2A3148" stroke-width="2"/>
  <text x="84" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="17" font-weight="700" fill="#F4F6FB">Background</text>
  <text x="84" y="394" font-family="Consolas, monospace" font-size="15" fill="#9AA3BA">#0B0D14</text>
  <text x="84" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="12" fill="#9AA3BA">Primary canvas</text>

  <rect x="312" y="204" width="224" height="232" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="332" y="224" width="88" height="104" rx="12" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="428" y="224" width="88" height="104" rx="12" fill="#1D2335" stroke="#2A3148" stroke-width="2"/>
  <text x="332" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="17" font-weight="700" fill="#F4F6FB">Surface / Raised</text>
  <text x="332" y="394" font-family="Consolas, monospace" font-size="14" fill="#9AA3BA">#141826 / #1D2335</text>
  <text x="332" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="12" fill="#9AA3BA">Glass cards &amp; controls</text>

  <rect x="560" y="204" width="256" height="232" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="580" y="224" width="216" height="104" rx="12" fill="url(#dgrad)"/>
  <text x="580" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="17" font-weight="700" fill="#F4F6FB">Primary Gradient</text>
  <text x="580" y="394" font-family="Consolas, monospace" font-size="14" fill="#22D3EE">#7C5CFF → #22D3EE</text>
  <text x="580" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="12" fill="#9AA3BA">Key actions &amp; logo only</text>

  <rect x="840" y="204" width="320" height="232" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="860" y="224" width="86" height="104" rx="12" fill="#FF4D6A"/>
  <rect x="957" y="224" width="86" height="104" rx="12" fill="#34D399"/>
  <rect x="1054" y="224" width="86" height="104" rx="12" fill="#FBBF24"/>
  <text x="860" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="17" font-weight="700" fill="#F4F6FB">Semantic Accents</text>
  <text x="860" y="394" font-family="Consolas, monospace" font-size="13" fill="#9AA3BA">#FF4D6A  #34D399  #FBBF24</text>
  <text x="860" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="12" fill="#9AA3BA">REC dot • NVENC OK • Alerts</text>

  <rect x="1184" y="204" width="352" height="232" rx="16" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="1212" y="278" font-family="Segoe UI, Arial, sans-serif" font-size="44" font-weight="700" fill="#F4F6FB">Aa Bb</text>
  <text x="1212" y="316" font-family="Segoe UI, Arial, sans-serif" font-size="18" fill="#22D3EE">Sora Headings + Inter UI</text>
  <text x="1212" y="366" font-family="Segoe UI, Arial, sans-serif" font-size="17" font-weight="700" fill="#F4F6FB">Bundled Typography</text>
  <text x="1212" y="394" font-family="Segoe UI, Arial, sans-serif" font-size="13" fill="#9AA3BA">100% local (@fontsource)</text>
  <text x="1212" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="12" fill="#9AA3BA">Dark + matching Light theme</text>
</svg>`;

savePng(hotkeysSvg, "hotkeys-controls.png");
savePng(telemetrySvg, "verified-telemetry.png");
savePng(designSvg, "design-system.png");
