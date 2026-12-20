<div align="center">
  <img src="src-tauri/icons/128x128.png" width="72" height="72" alt="CineCast Logo" />
  <h1>CineCast</h1>
  <p><strong>Local desktop watch party host &amp; high-FPS screen share — zero accounts, zero cloud storage, browser-ready.</strong></p>
  <p>
    <a href="https://github.com/Inqvizi/cinecast/releases/latest">
      <img src="https://img.shields.io/github/v/release/Inqvizi/cinecast?style=flat-square&color=E5943C" alt="Latest Release" />
    </a>
    <a href="https://github.com/Inqvizi/cinecast/actions/workflows/ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/Inqvizi/cinecast/ci.yml?style=flat-square&label=CI" alt="CI Status" />
    </a>
    <a href="./LICENSE">
      <img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-informational?style=flat-square" alt="Windows" />
    <img src="https://img.shields.io/badge/stack-Rust%20%7C%20Tauri%20v2%20%7C%20React-222222?style=flat-square" alt="Tech Stack" />
  </p>
  <p>
    <strong>English</strong> &nbsp;·&nbsp; <a href="./README.uk.md">Українська</a>
  </p>
</div>

---

**CineCast** is a free, open-source desktop host app (Tauri v2 + embedded Axum server) that lets you play local movies like VLC or share your screen at `1080p / 1440p @ 60fps` while friends watch directly in their browser (or in the desktop app) via a single link — keeping your voice chat in Discord.

## Why CineCast

- **Local-First & Private:** **0 accounts, 0 ads, 0 telemetry.** Your movies never get uploaded to third-party servers — they stream straight from your PC over LAN or a temporary Cloudflare Quick Tunnel.
- **Instant Jump to Any Hour:** Lazy HLS with FFmpeg input seeking (`-ss` before `-i`) lets you click `02:30:00` or press `Ctrl+G` and start rendering right from that second in ~1–2s.
- **Multi-Codec Ready:** Lossless `-c:v copy` for H.264; automatic GPU/CPU H.264 transcoding (`h264_nvenc` → `h264_amf` → `h264_qsv` → `libx264`) for HEVC / AV1 / VP9; on-demand stereo AAC for all audio tracks (`DTS`, `AC-3`, `TrueHD`, `FLAC`, `Opus`).
- **Signed Auto-Updates:** Built-in `tauri-plugin-updater` pulls signed releases directly from GitHub Releases — friends update in 1 click without re-downloading installers manually.
- **Utilitarian Dark UI:** Charcoal console (`#0B0C0E` / `#14161A`), single warm amber accent (`#E5943C`), `tabular-nums` monospace telemetry, ≥95% video viewport, auto-hiding controls (`2.5s` idle), bilingual `EN / UA`.

---

## Screenshots

| Cinema Mode (Audio & Subtitles Popover) | High-FPS Screen Share & Telemetry HUD |
| :---: | :---: |
| ![CineCast Cinema Mode](docs/screenshots/cinema-mode.png) | ![CineCast Screen Share Mode](docs/screenshots/screen-share.png) |

<p align="center"><sub>UI preview renders illustrating CineCast's Cinema Mode and Screen Share Mode layouts.</sub></p>

---

## Download & Safety Notice

Official Windows builds are distributed **only** from:
- **[GitHub Releases](https://github.com/Inqvizi/cinecast/releases/latest)** (`CineCast_x.y.z_x64-setup.exe`)
- Or directly from a friend's running CineCast host via the **Desktop App** button in the top bar (`/api/download/desktop`).

> [!NOTE]
> The Windows installer is built directly by GitHub Actions without a paid EV code-signing certificate. If Windows SmartScreen warns about an unknown publisher, click **More info → Run anyway**.

---

## Two Modes in One Room

| Mode | How It Works |
| --- | --- |
| **Cinema Mode** | Drag-and-drop `.mkv` / `.mp4` / `.mov` / `.webm` (or native file picker). `ffprobe` inspects streams in `<0.5s`. Lazy HLS starts `ffmpeg` only when needed, remuxes H.264 losslessly (`-c:v copy`) or auto-transcodes HEVC/AV1/VP9 via GPU (`h264_nvenc`). Embedded subtitles extract to `.vtt`; host can upload external `.srt`/`.vtt`. Supports `Ctrl+G` jump-to-time and `localStorage` auto-resume. |
| **Screen Share Mode** | `getDisplayMedia` at `1080p` / `1440p @ 60fps` with raw audio (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`). WebRTC P2P Mesh signaled over WebSocket, H.264 codec preference, adjustable bitrate (`2–12 Mbps`), `contentHint` (`Motion` / `Detail`), Opus stereo SDP tuning, and live `getStats()` HUD. |

### Access Control & Per-Viewer Independence

| Scope | Controls |
| --- | --- |
| **Host only (always)** | Switching `Cinema` ↔ `Screen Share`, opening media files, uploading `.srt`/`.vtt`, starting/stopping Cloudflare Tunnel, changing room policy. |
| **Toggleable (`Host only` ↔ `Everyone`)** | `Play` / `Pause` / `Seek` (enforced server-side). |
| **Always per-viewer (local)** | Volume & `Mute`, Fullscreen (`F`), top/bottom bar auto-hide (`2.5s`), audio track, subtitle track, subtitle size (`SM`/`MD`/`LG`) & offset (`±0.5s`), Telemetry `HUD` (`H`), language (`EN / UA`). |

---

## Architecture

```mermaid
flowchart LR
  subgraph Host["Host PC (Tauri v2 Desktop)"]
    UI["React + TS + Vite + Tailwind v4\n(WebView2 Host UI)"]
    AX["Embedded Axum + Tokio Server\n(:38420 HTTP + /ws)"]
    FF["FFmpeg / FFprobe\n(Lazy HLS, NVENC, VTT, Range 206)"]
    CF["cloudflared Quick Tunnel\n(trycloudflare.com)"]
    UPD["GitHub Releases Updater\n(latest.json + minisign)"]
  end

  subgraph Viewers["Friends (Browser or Desktop App)"]
    WEB["Browser Viewer\n(Same React Build + hls.js)"]
    APP["Desktop Viewer\n(Join Room via Invite / PIN)"]
  end

  UI <-->|"Tauri IPC"| AX
  AX --> FF
  AX <-->|"HTTP / HLS / WS Sync"| WEB
  AX <-->|"HTTP / HLS / WS Sync"| APP
  AX <--> CF
  CF <-->|"HTTPS / WSS"| WEB
  CF <-->|"HTTPS / WSS"| APP
  UI <-.->|"WebRTC P2P Mesh\n(60fps, H.264, Opus stereo)"| WEB
  UI <-.->|"WebRTC P2P Mesh"| APP
  UI -.->|"Signed Auto-Update"| UPD
```

### Sync Engine
- Server holds authoritative state: `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- Clients send 3 quick NTP-style WebSocket `ping`/`pong` exchanges (picking lowest RTT, refreshed every 30s).
- Drift policy: `<0.3s` synced (`1.0x`), `0.3–1.5s` soft sync (`0.95x` / `1.05x`), `>1.5s` hard seek.
- Synthetic `<video>` reload events never echo `seek: 0` back to the room.
- Closing CineCast terminates all spawned child processes (`ffmpeg`, `cloudflared`) and deletes temporary HLS segment directories.

---

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Space` / `K` | Play / Pause (Cinema Mode) |
| `←` / `→` | Seek `-5s` / `+5s` (`Shift`: `±30s`, `Ctrl`: `±60s`) |
| `J` / `L` | Seek `-10s` / `+10s` |
| `Ctrl+G` | Jump to exact timestamp (`1:45:00`, `MM:SS`, or seconds) |
| `↑` / `↓` | Local volume `+5%` / `-5%` |
| `M` | Mute / Unmute local audio |
| `F` | Toggle fullscreen (local) |
| `H` | Toggle Room Telemetry HUD |
| Double-click video | Left: `-10s` · Center: Fullscreen · Right: `+10s` |

---

## Quick Start (Development)

### Prerequisites
- **Node.js** `20+` and `npm`
- **Rust** (`rustup`, stable toolchain with `clippy` & `rustfmt`)
- **FFmpeg & FFprobe** on `PATH` (or `CINECAST_FFMPEG` / `CINECAST_FFPROBE`)
- **cloudflared** on `PATH` (optional, for public quick tunnels; or `CINECAST_CLOUDFLARED`)
- **Windows:** Visual Studio Build Tools (MSVC) + WebView2 Runtime

```bash
git clone https://github.com/Inqvizi/cinecast.git
cd cinecast
npm install

# Run desktop app in dev mode
npm run tauri dev

# Build Windows NSIS installer
npm run tauri build
```

### Verification Gates (CI)

```bash
npm run check:i18n   # en.json ↔ uk.json key parity
npm run typecheck    # tsc --noEmit
npm run build        # production Vite bundle

cd src-tauri
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

---

## Troubleshooting

- **LAN friends cannot connect:** Allow `cinecast.exe` (or TCP port `38420`) through Windows Defender Firewall on Private networks.
- **`ffmpeg not found` / `cloudflared not found`:** Confirm they work in PowerShell (`ffmpeg -version`, `cloudflared --version`) or set `CINECAST_FFMPEG`, `CINECAST_FFPROBE`, `CINECAST_CLOUDFLARED`.
- **Tunnel stays on `Starting...`:** Check that outbound HTTPS/QUIC isn't blocked by a VPN or firewall.
- **No audio in Screen Share:** Check *"Also share system/tab audio"* in the capture picker. The host's own preview is intentionally muted to prevent echo.
- **Experimental pure-Rust client:** An isolated `egui` + embedded `mpv --wid=<HWND>` prototype lives on the unmerged branch `exp/rust-desktop-libmpv` (`crates/cinecast-desktop/`).

---

## Contributing & Rules

See [AGENTS.md](./AGENTS.md) for architecture invariants, UI/UX design tokens, localization rules, and Git branching workflow (`main` / `develop` / feature branches).

## License

Released under the **[MIT License](./LICENSE)** © 2026 Oleksandr Firko (Inqvizi).
