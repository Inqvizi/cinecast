# CineCast

**English** | [Українська](./README.uk.md)

A hybrid **Tauri v2 desktop host + embedded Axum web server** watch party and high-FPS screen sharing app. Host movies locally like VLC or stream your screen at `1080p/1440p @ 60fps` with raw stereo audio while friends join from any browser via a link — keeping your voice chat in Discord.

---

## Features

| Mode | Capabilities |
| --- | --- |
| **Cinema Mode (Local File)** | Drag-and-drop `.mkv`/`.mp4` (or native file picker); `ffprobe` stream inspection (`GET /api/media/info`); dynamic HLS master playlist (`/hls/master.m3u8`) with lossless video remux (`-c:v copy`); on-demand per-track AAC stereo audio (`-c:a aac -ac 2 -b:a 192k`); embedded WebVTT subtitle extraction; external `.srt`/`.vtt` upload with local font size (`SM`/`MD`/`LG`) and `±0.5s` timing offset. |
| **Screen Share Mode (High-FPS)** | `getDisplayMedia` at `1080p` or `1440p` @ `60fps` with raw audio (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`); WebRTC P2P Mesh signaled over WebSocket; unlocked `maxBitrate` (`8–12 Mbps`, `degradationPreference: 'maintain-framerate'`); configurable `contentHint` (`motion` / `detail`); Opus stereo SDP tuning; live `getStats()` telemetry HUD. |

### Core Engineering Highlights
- **Authoritative Sync Engine:** Server stores `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`. Clients run 3 quick NTP-style WebSocket `ping`/`pong` exchanges (picking the lowest-RTT sample, refreshed every 30s). Drift `<0.3s` stays synced (`1.0x`), `0.3–1.5s` applies soft sync (`0.95x`/`1.05x`), and `>1.5s` hard-seeks under an explicit `isRemoteUpdate` echo-loop guard.
- **Per-Viewer Independence:** Switching audio tracks, subtitle tracks, font size, timing offset, or local volume never affects room sync — ideal for balancing movie/game audio against Discord voice chat.
- **Access Control:** Viewers authenticate via URL token (`?key=<token>`) or a 4-digit room PIN. Host can toggle **Everyone** vs. **Host only** control enforced server-side.
- **Cloudflare Quick Tunnel & Auto-Cleanup:** Built-in `cloudflared` tunnel manager with one-click **Copy Link**. All spawned `ffmpeg` and `cloudflared` processes are tracked with `kill_on_drop(true)` and explicitly terminated alongside temporary HLS directories on exit or media switch.
- **Bilingual UI (EN / UA):** `i18next` with automatic browser/OS detection, `EN / UA` toggle persisted in `localStorage` (`cinecast.lang`), and CI-enforced 100% key parity.

---

## Architecture

```mermaid
flowchart LR
  subgraph Host["Host Machine (Tauri v2 Desktop)"]
    UI["React + TS + Vite + Tailwind v4\n(WebView2 Host UI)"]
    IPC["Tauri IPC Commands\n(dialog, drag-drop, tunnel, bootstrap)"]
    AX["Embedded Axum + Tokio Server\n(:38420 HTTP + /ws)"]
    FF["FFmpeg / FFprobe\n(-c:v copy, on-demand AAC, VTT)"]
    TMP["Session Temp Cache\n(<temp>/cinecast-<id>)"]
    CF["cloudflared Quick Tunnel\n(trycloudflare.com)"]
  end

  subgraph Viewers["Friends (Any Modern Browser)"]
    BUI["Same React Build\n(hls.js + WebRTC + i18n)"]
  end

  UI <--> IPC
  IPC <--> AX
  AX --> FF
  FF --> TMP
  TMP --> AX
  AX <-->|"HTTP / HLS / WS Sync & Signaling"| BUI
  AX <--> CF
  CF <-->|"HTTPS / WSS"| BUI
  UI <-.->|"WebRTC P2P Mesh\n(60fps, 8-12 Mbps, Opus stereo)"| BUI
```

---

## Prerequisites

- **Node.js** `20+` (verified with `22.x`) and `npm`
- **Rust** (`rustup`, stable toolchain with `clippy` and `rustfmt`)
- **FFmpeg & FFprobe** on `PATH` (or via `CINECAST_FFMPEG` / `CINECAST_FFPROBE`)
- **cloudflared** on `PATH` (optional, required for public Quick Tunnels; or `CINECAST_CLOUDFLARED`)
- **Windows:** Visual Studio Build Tools (MSVC) and WebView2 Runtime

Binary resolution order:
1. Bundled sidecar / executable directory
2. Explicit env override (`CINECAST_FFMPEG`, `CINECAST_FFPROBE`, `CINECAST_CLOUDFLARED`)
3. System `PATH`

---

## Quick Start

```bash
# Install frontend dependencies
npm install

# Run development desktop app (Vite + Tauri v2 + embedded Axum)
npm run tauri dev

# Build production desktop bundle
npm run tauri build
```

### Verification Commands (CI Gates)

```bash
# Frontend
npm run check:i18n
npm run typecheck
npm run build

# Rust backend
cd src-tauri
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

---

## Usage Guide

### Host Workflow
1. Launch **CineCast**. The embedded Axum server starts automatically and generates a unique `?key=<token>` and 4-digit **PIN**.
2. Open the **Share / Copy Link** popover in the top bar:
   - Copy the **LAN URL** for local friends, or click **Start Tunnel** to create a temporary `https://*.trycloudflare.com` link.
   - Choose **Everyone** or **Host only** playback control.
3. **Cinema Mode:** Drag and drop an `.mkv` or `.mp4` file directly onto the window (or click **Select Media File**). Drop `.srt`/`.vtt` files at any time to attach external subtitles.
4. **Screen Share Mode:** Switch to **Screen Share**, pick `1080p`/`1440p`, tune bitrate (`8–12 Mbps`) and content hint (`Motion` for video/games, `Detail` for text/code), then click **Share Screen**.

### Viewer Workflow
1. Open the host's invite link (`?key=<token>`) in a Chromium, Firefox, or Safari browser — or open the base URL and enter the 4-digit **PIN** with your display name.
2. Adjust your local volume slider independently to balance the movie/stream with Discord voice chat.
3. In **Cinema Mode**, click the **Subtitles** button to open the two-column **Audio | Subtitles** popover: switch audio languages, pick subtitles, upload an `.srt` file, adjust font size, or shift timing by `±0.5s`.
4. Toggle **HUD** (`H`) to inspect live stream telemetry (`1080p · 60fps · 9.2 Mbps`), participant list, ping (`ms`), and sync drift.

---

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Space` | Play / Pause (Cinema Mode) |
| `←` / `→` | Seek `-5s` / `+5s` |
| `↑` / `↓` | Local volume `+5%` / `-5%` |
| `M` | Mute / Unmute local audio |
| `F` | Toggle fullscreen |
| `H` | Toggle Room Telemetry HUD |

---

## Troubleshooting

- **Friends on LAN cannot connect:** Allow `cinecast.exe` (or TCP port `38420`) through Windows Defender Firewall for Private networks.
- **Black screen or no video in Cinema Mode:** Cinema Mode uses lossless video remux (`-c:v copy`). Browsers play **H.264 (AVC)** universally; **HEVC/H.265** requires hardware decoder support (Edge/Safari on supported GPUs).
- **`ffmpeg not found` / `cloudflared not found`:** Verify `ffmpeg -version`, `ffprobe -version`, and `cloudflared --version` work in your terminal, or set `CINECAST_FFMPEG`, `CINECAST_FFPROBE`, and `CINECAST_CLOUDFLARED`.
- **No audio in Screen Share:** Check "Also share tab/system audio" in the browser/WebView capture dialog. Note that the host's own preview is intentionally muted to prevent echo loops.
- **Tunnel stays on "Starting...":** Ensure outbound HTTPS/QUIC traffic isn't blocked by a VPN or firewall and that `cloudflared` is up to date.

---

## Repository Structure

See [AGENTS.md](./AGENTS.md) for the full architecture contract, UI/UX design tokens, localization rules, and Git branching workflow (`main` / `develop` / feature branches).
