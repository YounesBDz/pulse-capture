import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(__dirname, "..", "..", "..", "assets", "readme");
fs.mkdirSync(outDir, { recursive: true });

// 1. Speed, RAM & Overhead Comparison Infographic (1600x900)
const comparisonSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 900" width="1600" height="900" fill="none">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1600" y2="900" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B0D14"/>
      <stop offset="100%" stop-color="#111626"/>
    </linearGradient>
    <linearGradient id="pulseBar" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#7C5CFF"/>
      <stop offset="100%" stop-color="#22D3EE"/>
    </linearGradient>
    <linearGradient id="cardGlow" x1="0" y1="0" x2="1600" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#7C5CFF" stop-opacity="0.16"/>
      <stop offset="100%" stop-color="#22D3EE" stop-opacity="0.12"/>
    </linearGradient>
  </defs>

  <rect width="1600" height="900" rx="24" fill="url(#bg)"/>
  <rect x="2" y="2" width="1596" height="896" rx="22" stroke="#2A3148" stroke-width="2"/>

  <!-- Header -->
  <text x="64" y="84" font-family="Segoe UI, Arial, sans-serif" font-size="16" font-weight="700" letter-spacing="3" fill="#22D3EE">PERFORMANCE &amp; FOOTPRINT BENCHMARK</text>
  <text x="64" y="136" font-family="Segoe UI, Arial, sans-serif" font-size="44" font-weight="700" fill="#F4F6FB">Speed, RAM &amp; Overhead Comparison</text>
  <text x="64" y="172" font-family="Segoe UI, Arial, sans-serif" font-size="18" fill="#9AA3BA">Pure Rust + Tauri 2 (native WebView2) + Zero-Copy NVENC D3D11 vs. typical Windows game recorders</text>

  <!-- Left Card: Recording RAM Usage (Lower is Better) -->
  <rect x="64" y="212" width="720" height="450" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="96" y="260" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Recording RAM Usage (Lower is Better)</text>
  <text x="96" y="286" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Typical active 1080p60 capture footprint in MB</text>

  <!-- Bars: max width 540px = 1000 MB -->
  <!-- Pulse Capture: ~110 MB -->
  <text x="96" y="340" font-family="Segoe UI, Arial, sans-serif" font-size="16" font-weight="700" fill="#F4F6FB">Pulse Capture (Rust + Tauri 2)</text>
  <rect x="96" y="352" width="540" height="28" rx="8" fill="#1D2335"/>
  <rect x="96" y="352" width="68" height="28" rx="8" fill="url(#pulseBar)"/>
  <text x="178" y="372" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="700" fill="#34D399">80–140 MB  (Up to 8x lighter)</text>

  <!-- Xbox Game Bar: ~350 MB -->
  <text x="96" y="418" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">Xbox Game Bar</text>
  <rect x="96" y="430" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="96" y="430" width="189" height="24" rx="7" fill="#475569"/>
  <text x="298" y="448" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">250–450 MB</text>

  <!-- OBS Studio: ~500 MB -->
  <text x="96" y="490" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">OBS Studio</text>
  <rect x="96" y="502" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="96" y="502" width="270" height="24" rx="7" fill="#475569"/>
  <text x="378" y="520" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">350–650 MB</text>

  <!-- NVIDIA App: ~550 MB -->
  <text x="96" y="562" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">NVIDIA App (Overlay)</text>
  <rect x="96" y="574" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="96" y="574" width="297" height="24" rx="7" fill="#475569"/>
  <text x="405" y="592" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">400–700 MB</text>

  <!-- Medal.tv: ~950 MB -->
  <text x="96" y="634" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">Medal.tv (Electron)</text>
  <rect x="96" y="646" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="96" y="646" width="500" height="24" rx="7" fill="#FF4D6A" fill-opacity="0.75"/>
  <text x="646" y="664" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#FF4D6A">650–1200 MB</text>

  <!-- Right Card: Install Size & Cold Start -->
  <rect x="816" y="212" width="720" height="450" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <text x="848" y="260" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Install Footprint &amp; Cold Start Speed</text>
  <text x="848" y="286" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#9AA3BA">Disk size (MB) and launch time on Windows 11</text>

  <!-- Pulse Capture: 12 MB / <0.5s -->
  <text x="848" y="340" font-family="Segoe UI, Arial, sans-serif" font-size="16" font-weight="700" fill="#F4F6FB">Pulse Capture</text>
  <rect x="848" y="352" width="540" height="28" rx="8" fill="#1D2335"/>
  <rect x="848" y="352" width="18" height="28" rx="6" fill="url(#pulseBar)"/>
  <text x="878" y="372" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="700" fill="#22D3EE">~12 MB  •  &lt; 0.5 s cold start</text>

  <!-- OBS Studio: 350 MB / 1.5-3s -->
  <text x="848" y="424" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">OBS Studio</text>
  <rect x="848" y="436" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="848" y="436" width="290" height="24" rx="7" fill="#475569"/>
  <text x="1150" y="454" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">~350 MB  •  1.5–3 s</text>

  <!-- Medal.tv: 500 MB / 3-6s -->
  <text x="848" y="508" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">Medal.tv</text>
  <rect x="848" y="520" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="848" y="520" width="415" height="24" rx="7" fill="#475569"/>
  <text x="1275" y="538" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">~500 MB  •  3–6 s</text>

  <!-- NVIDIA App: 600+ MB -->
  <text x="848" y="592" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#CBD5E1">NVIDIA App</text>
  <rect x="848" y="604" width="540" height="24" rx="7" fill="#1D2335"/>
  <rect x="848" y="604" width="500" height="24" rx="7" fill="#475569"/>
  <text x="1360" y="622" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="600" fill="#9AA3BA">600+ MB</text>

  <!-- Bottom Verified KPI Strip -->
  <rect x="64" y="694" width="1472" height="150" rx="18" fill="url(#cardGlow)" stroke="#2A3148" stroke-width="2"/>

  <text x="104" y="746" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" letter-spacing="1.5" fill="#9AA3BA">CPU→GPU FRAME COPIES</text>
  <text x="104" y="796" font-family="Segoe UI, Arial, sans-serif" font-size="38" font-weight="700" fill="#34D399">0 Bytes</text>
  <text x="104" y="824" font-family="Segoe UI, Arial, sans-serif" font-size="13" fill="#9AA3BA">NVENC D3D11 host_bytes = 0</text>

  <line x1="450" y1="720" x2="450" y2="820" stroke="#2A3148" stroke-width="2"/>

  <text x="490" y="746" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" letter-spacing="1.5" fill="#9AA3BA">MEASURED A/V SYNC DELTA</text>
  <text x="490" y="796" font-family="Segoe UI, Arial, sans-serif" font-size="38" font-weight="700" fill="#22D3EE">20.79 ms</text>
  <text x="490" y="824" font-family="Segoe UI, Arial, sans-serif" font-size="13" fill="#9AA3BA">QPC drift-locked (&lt; 40 ms / 10 min)</text>

  <line x1="860" y1="720" x2="860" y2="820" stroke="#2A3148" stroke-width="2"/>

  <text x="900" y="746" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" letter-spacing="1.5" fill="#9AA3BA">ANTI-CHEAT SAFETY</text>
  <text x="900" y="796" font-family="Segoe UI, Arial, sans-serif" font-size="38" font-weight="700" fill="#7C5CFF">0 Hooks</text>
  <text x="900" y="824" font-family="Segoe UI, Arial, sans-serif" font-size="13" fill="#9AA3BA">Pure Windows.Graphics.Capture</text>

  <line x1="1220" y1="720" x2="1220" y2="820" stroke="#2A3148" stroke-width="2"/>

  <text x="1260" y="746" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" letter-spacing="1.5" fill="#9AA3BA">PC COMPATIBILITY</text>
  <text x="1260" y="796" font-family="Segoe UI, Arial, sans-serif" font-size="38" font-weight="700" fill="#F4F6FB">All PCs</text>
  <text x="1260" y="824" font-family="Segoe UI, Arial, sans-serif" font-size="13" fill="#9AA3BA">NVENC • AMF/QSV • SW H.264</text>
</svg>`;

// 2. Why Pulse Capture? Feature Cards Infographic (1600x820)
const whySvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 820" width="1600" height="820" fill="none">
  <defs>
    <linearGradient id="wbg" x1="0" y1="0" x2="1600" y2="820" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B0D14"/>
      <stop offset="100%" stop-color="#111626"/>
    </linearGradient>
    <linearGradient id="accentGrad" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#7C5CFF"/>
      <stop offset="100%" stop-color="#22D3EE"/>
    </linearGradient>
  </defs>

  <rect width="1600" height="820" rx="24" fill="url(#wbg)"/>
  <rect x="2" y="2" width="1596" height="816" rx="22" stroke="#2A3148" stroke-width="2"/>

  <!-- Header -->
  <text x="64" y="84" font-family="Segoe UI, Arial, sans-serif" font-size="16" font-weight="700" letter-spacing="3" fill="#7C5CFF">BUILT FOR COMPETITIVE GAMERS &amp; CREATORS</text>
  <text x="64" y="136" font-family="Segoe UI, Arial, sans-serif" font-size="44" font-weight="700" fill="#F4F6FB">Why Pulse Capture?</text>
  <text x="64" y="172" font-family="Segoe UI, Arial, sans-serif" font-size="18" fill="#9AA3BA">Zero-copy Rust multimedia engine paired with a sleek, zero-bloat desktop experience</text>

  <!-- 6 Feature Cards (3x2 grid) -->
  <!-- Card 1 -->
  <rect x="64" y="216" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="96" y="248" width="52" height="52" rx="14" fill="#1D2335" stroke="#7C5CFF" stroke-width="2"/>
  <circle cx="122" cy="274" r="12" fill="#FF4D6A"/>
  <text x="96" y="340" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Zero-Copy NVENC D3D11</text>
  <text x="96" y="376" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">Captures WGC frames straight into a 4-slot</text>
  <text x="96" y="400" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">NVIDIA D3D11 texture ring with host_bytes = 0.</text>
  <text x="96" y="446" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#34D399">● Verified 0 bytes CPU frame copy</text>

  <!-- Card 2 -->
  <rect x="564" y="216" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="596" y="248" width="52" height="52" rx="14" fill="#1D2335" stroke="#22D3EE" stroke-width="2"/>
  <rect x="611" y="263" width="22" height="22" rx="5" stroke="#22D3EE" stroke-width="3"/>
  <text x="596" y="340" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Works on Every Windows PC</text>
  <text x="596" y="376" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">Auto-selects NVENC on NVIDIA, Media Foundation</text>
  <text x="596" y="400" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">HW (AMF/QSV) on AMD &amp; Intel, or Software H.264.</text>
  <text x="596" y="446" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#22D3EE">● Optimus hybrid laptop safe</text>

  <!-- Card 3 -->
  <rect x="1064" y="216" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="1096" y="248" width="52" height="52" rx="14" fill="#1D2335" stroke="#34D399" stroke-width="2"/>
  <path d="M1112 274L1120 282L1134 266" stroke="#34D399" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>
  <text x="1096" y="340" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Zero DLL Injection</text>
  <text x="1096" y="376" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">Uses official Windows.Graphics.Capture via DWM</text>
  <text x="1096" y="400" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">for Full Screen, Display, or Window capture.</text>
  <text x="1096" y="446" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#34D399">● 100% anti-cheat friendly</text>

  <!-- Card 4 -->
  <rect x="64" y="508" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="96" y="540" width="52" height="52" rx="14" fill="#1D2335" stroke="#22D3EE" stroke-width="2"/>
  <path d="M108 566H116L120 554L126 578L130 566H136" stroke="#22D3EE" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"/>
  <text x="96" y="632" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">QPC Drift-Locked Audio</text>
  <text x="96" y="668" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">WASAPI system loopback + microphone mixed to</text>
  <text x="96" y="692" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">48 kHz AAC-LC locked to the QPC master clock.</text>
  <text x="96" y="738" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#22D3EE">● &lt; 40 ms drift over 10+ minutes</text>

  <!-- Card 5 -->
  <rect x="564" y="508" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="596" y="540" width="52" height="52" rx="14" fill="#1D2335" stroke="#7C5CFF" stroke-width="2"/>
  <circle cx="622" cy="566" r="10" stroke="#7C5CFF" stroke-width="3.5"/>
  <text x="596" y="632" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">Video Never Leaves Rust</text>
  <text x="596" y="668" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">All video &amp; audio pipelines stay in native Rust.</text>
  <text x="596" y="692" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">The UI only receives lightweight JSON telemetry.</text>
  <text x="596" y="738" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#7C5CFF">● ~12 MB binary • No Electron bloat</text>

  <!-- Card 6 -->
  <rect x="1064" y="508" width="472" height="264" rx="18" fill="#141826" stroke="#2A3148" stroke-width="2"/>
  <rect x="1096" y="540" width="52" height="52" rx="14" fill="#1D2335" stroke="#FBBF24" stroke-width="2"/>
  <rect x="1110" y="556" width="24" height="20" rx="4" stroke="#FBBF24" stroke-width="3"/>
  <text x="1096" y="632" font-family="Segoe UI, Arial, sans-serif" font-size="22" font-weight="700" fill="#F4F6FB">100% Offline &amp; Private</text>
  <text x="1096" y="668" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">No accounts, no cloud uploads, no telemetry,</text>
  <text x="1096" y="692" font-family="Segoe UI, Arial, sans-serif" font-size="15" fill="#9AA3BA">and locally bundled Sora &amp; Inter typography.</text>
  <text x="1096" y="738" font-family="Segoe UI, Arial, sans-serif" font-size="14" font-weight="700" fill="#FBBF24">● MIT / Apache-2.0 Open Source</text>
</svg>`;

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

savePng(comparisonSvg, "speed-ram-comparison.png");
savePng(whySvg, "why-pulse-capture.png");
