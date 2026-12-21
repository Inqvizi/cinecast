<div align="center">
  <img src="src-tauri/icons/128x128.png" width="72" height="72" alt="CineCast Logo" />
  <h1>CineCast</h1>
  <p>A local desktop watch party host &amp; high-FPS screen share.<br />Stream movies from your PC, watch together in any browser or desktop app.</p>
  <p>
    <strong>English</strong> &nbsp;·&nbsp; <a href="./README.uk.md">Українська</a>
  </p>
</div>

## Download

| | x64 (Windows 10/11) |
| --- | --- |
| **Native GPUI Desktop (Recommended)** | [CineCast-GPUI-Win64.zip](https://github.com/Inqvizi/cinecast/releases/download/v0.2.0/CineCast-GPUI-Win64.zip) (`~62 MB RAM`, `libmpv-2.dll` + embedded web UI) |
| **Browser viewer** | No install needed — open the host's invite link |
| **Legacy Tauri v2 Installer** | [CineCast_0.1.0_x64-setup.exe](https://github.com/Inqvizi/cinecast/releases/download/v0.1.0/CineCast_0.1.0_x64-setup.exe) |

Not sure what your friends need? Only the **host** needs to run CineCast — friends can join straight from any browser (no install!), or unpack `CineCast-GPUI-Win64.zip` for native **~62 MB RAM** DirectX 11 playback with zero transcoding and low-latency screen share.

[All releases](https://github.com/Inqvizi/cinecast/releases) · [Install](#install) · [Keyboard shortcuts](#keyboard-shortcuts) · [Building from source](#building-from-source)

> [!IMPORTANT]
> **CineCast** is published only here on [GitHub Releases](https://github.com/Inqvizi/cinecast/releases) (or served directly by a friend's running host via the **Desktop App** button at `/api/download/desktop`). Other download sites are not run by me.
>
> The Windows installer is built by GitHub Actions without a paid EV code-signing certificate, so **Windows SmartScreen** may show a warning on first launch — click **More info → Run anyway**. CineCast never asks for administrator rights to run.

<br />

<table>
  <tr>
    <td align="center" width="25%">
      <strong>~62 MB</strong><br />
      <sub>native GPUI desktop RAM</sub><br />
      <sub>DirectX 11 + embedded <code>libmpv-2.dll</code></sub>
    </td>
    <td align="center" width="25%">
      <strong>0 B SSD</strong><br />
      <sub>native Screen Share writes</sub><br />
      <sub>in-RAM MPEG-TS · ~0.3–0.6 s latency</sub>
    </td>
    <td align="center" width="25%">
      <strong>60 fps</strong><br />
      <sub>DXGI <code>ddagrab</code> &amp; WebRTC</sub><br />
      <sub>720p / 1080p / 1440p · window picker</sub>
    </td>
    <td align="center" width="25%">
      <strong>0</strong><br />
      <sub>accounts, ads, or telemetry</sub><br />
      <sub>free &amp; open source (MIT)</sub>
    </td>
  </tr>
</table>

## Why CineCast

- **Your files never leave your PC.** Movies aren't uploaded to a cloud server. CineCast runs a lightweight embedded Axum server on your machine and shares it over LAN or a temporary Cloudflare Quick Tunnel — you keep talking in Discord voice chat.
- **No waiting 15 minutes to start watching.** Lazy HLS starts `ffmpeg` only when playback needs it. H.264 remuxes losslessly (`-c:v copy`); HEVC, AV1, and VP9 auto-transcode via your GPU (`h264_nvenc` → `h264_amf` → `h264_qsv` → `libx264`).
- **Jump straight to `02:30:00`.** Click anywhere on the timeline or press `Ctrl+G`. CineCast stops the old `ffmpeg` process and restarts it with input seeking (`-ss` before `-i`), so jumping deep into a 3-hour movie takes ~1–2 seconds.
- **Built for real watch parties.** Per-viewer volume & mute (to balance against Discord), per-viewer fullscreen, per-viewer audio track & subtitle switching, and server-enforced host-only controls so nobody accidentally pauses or changes modes.
- **Automatic cloud updates.** Built-in `tauri-plugin-updater` quietly checks signed GitHub Releases (`latest.json`). Friends click **Update** once — no more re-sending installers.
- **Zero "AI slop" UI.** Charcoal graphite palette (`#0B0C0E` / `#14161A`), one restrained amber accent (`#E5943C`), `IBM Plex Sans` + `JetBrains Mono` (`tabular-nums`), Lucide vector icons, ≥95% video viewport, and bilingual `EN / UA`.

If CineCast is useful for your movie nights, a ⭐ on GitHub helps other people find it.

## Screenshots

| Cinema Mode (Audio & Subtitles) | Screen Share Mode (60 fps & Telemetry HUD) |
| :---: | :---: |
| ![CineCast Cinema Mode](docs/screenshots/cinema-mode.png) | ![CineCast Screen Share Mode](docs/screenshots/screen-share.png) |

<p align="center"><sub>UI preview renders illustrating CineCast's Cinema Mode and Screen Share Mode layouts.</sub></p>

## Features

- **Cinema Mode (Local Files):** Drag-and-drop `.mkv`, `.mp4`, `.mov`, or `.webm` (or open via native picker). `ffprobe` inspects video, audio, and subtitle streams in `< 0.5 s`. On-demand stereo AAC transcoding handles `DTS`, `AC-3`, `TrueHD`, `FLAC`, and `Opus`.
- **High-FPS Screen Share Mode:** `getDisplayMedia` at `1080p` / `1440p @ 60 fps` with raw audio (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`). WebRTC P2P Mesh over the room WebSocket, H.264 preference, adjustable bitrate (`2–12 Mbps`), `contentHint` (`Motion` / `Detail`), Opus stereo SDP tuning, and live `getStats()` HUD.
- **Subtitles & Audio Tracks:** Embedded text subtitles extract to `.vtt`; host can upload external `.srt` / `.vtt`. Each viewer independently picks audio track, subtitle track, size (`SM` / `MD` / `LG`), and timing offset (`±0.5s`). Subtitles stay synced across `-ss` jumps.
- **VLC-Style Seeking & Resume:** Buffer bar, hover timecode preview, drag scrubbing, double-click zones (`-10s` / fullscreen / `+10s`), `Ctrl+G` jump-to-time modal, and `localStorage` auto-resume per filename.
- **Access Control & Permissions:** Rooms require `?key=<token>` or a 4-digit PIN. Mode switching, file opening, `.srt` uploads, and tunnel control are always host-only. `Play` / `Pause` / `Seek` follow the host's **Host only ↔ Everyone** toggle (enforced server-side).
- **One-Click Sharing:** Copy a LAN link or spin up a temporary `trycloudflare.com` Quick Tunnel from the top bar. Closing CineCast terminates all spawned `ffmpeg` / `cloudflared` processes and deletes temporary HLS directories.
- **Per-Viewer Independence:** Volume, Mute, Fullscreen (`F`), auto-hiding top/bottom bars (`2.5 s` idle), Telemetry HUD (`H`), and language (`EN / UA`) are strictly local to each viewer.
- **Native Rust Desktop (`crates/cinecast-desktop`):** GPU-rendered **GPUI 0.3 (DirectX 11)** desktop app with in-process **`libmpv-2.dll`** (`~62 MB RAM`), embedded web UI (`rust-embed`), built-in `1.1.1.1` DoH DNS fallback for Cloudflare tunnels, **window & full-screen DXGI capture**, resolution (`720p/1080p/1440p`), FPS (`30/60`), bitrate (`4–12 Mbps`), and a **zero-SSD in-RAM MPEG-TS** live stream (`~0.3–0.6 s` latency) with a clean `LIVE` bar.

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
    APP["Desktop Viewer\n(Tauri or Experimental egui+mpv)"]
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

- Authoritative server state: `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- NTP-style clock offset: 3 quick WebSocket `ping` / `pong` exchanges on connect (lowest RTT wins, refreshed every 30 s).
- Drift policy: `< 0.3 s` synced (`1.0x`), `0.3–1.5 s` soft sync (`0.95x` / `1.05x`), `> 1.5 s` hard seek.
- Echo-loop guard prevents synthetic `<video>` reload events from resetting room playback to `00:00`.

## Install

- **Host (Windows 10/11 x64):** Download [`CineCast_0.1.0_x64-setup.exe`](https://github.com/Inqvizi/cinecast/releases/download/v0.1.0/CineCast_0.1.0_x64-setup.exe) and run it. No admin rights required for per-user install.
- **Prerequisites on Host PC:** [`ffmpeg` / `ffprobe`](https://ffmpeg.org/) on `PATH` (or `CINECAST_FFMPEG` / `CINECAST_FFPROBE`) and optionally [`cloudflared`](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/) for public links outside your LAN.
- **Friends (Browser):** Just open the invite link — nothing to install.
- **Friends (Desktop App):** Download from GitHub Releases or click **Desktop App** in the top bar while connected to a host.

CineCast checks GitHub Releases for signed updates (`latest.json`) and installs updates only when verified with its minisign public key.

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

## FAQ

<details>
<summary><strong>Why does Windows SmartScreen warn about the installer?</strong></summary>
<p>CineCast is built by GitHub Actions without a paid commercial code-signing certificate. Click <strong>More info → Run anyway</strong> to install. You can always inspect the source and CI build logs in this repository.</p>
</details>

<details>
<summary><strong>How do my friends connect?</strong></summary>
<p>On the same Wi-Fi/LAN, share the local URL shown in the top bar (allow TCP port <code>38420</code> in Windows Firewall if blocked). Over the internet, toggle the built-in Cloudflare Quick Tunnel to get a temporary <code>https://*.trycloudflare.com/?key=...</code> link.</p>
</details>

<details>
<summary><strong>Does changing subtitles or audio affect everyone else?</strong></summary>
<p>No. Audio tracks, subtitle tracks, font size, timing offset, volume, mute, fullscreen, HUD, and language are 100% local to each viewer.</p>
</details>

<details>
<summary><strong>No audio in Screen Share mode?</strong></summary>
<p>Make sure <em>"Also share system/tab audio"</em> is checked in the capture dialog. The host's own preview is intentionally muted to prevent echo.</p>
</details>

<details>
<summary><strong>What is <code>crates/cinecast-desktop</code>?</strong></summary>
<p>It is an experimental pure-Rust (<code>eframe</code>/<code>egui</code>) desktop viewer that embeds <code>mpv.exe --wid=&lt;HWND&gt;</code> directly inside a native Win32 window and speaks the same CineCast <code>/ws</code> sync protocol. It requires <code>mpv.exe</code> on the machine (e.g., via <code>winget install shinchiro.mpv</code>).</p>
</details>

## What CineCast won't do

- **Require accounts, logins, or subscriptions.**
- **Upload your movies to third-party cloud storage.**
- **Include ads, trackers, or telemetry.**
- **Replace Discord or build a bloated voice/video chat system.** Stay in Discord for voice; use CineCast for video.
- **Pop open flashing terminal windows** while running `ffmpeg`, `ffprobe`, or `cloudflared` (all child processes spawn with `CREATE_NO_WINDOW`).

## Feedback

Found a bug or have an idea? Open an issue on [GitHub Issues](https://github.com/Inqvizi/cinecast/issues). Include your CineCast version, Windows version, and whether you were hosting in Cinema Mode or Screen Share Mode.

## Building from source

Prerequisites: **Windows 10/11**, Visual Studio Build Tools (MSVC), **Rust** (`rustup` with `clippy` & `rustfmt`), **Node.js 20+**, **FFmpeg & FFprobe**, and optionally **cloudflared**.

```bash
git clone https://github.com/Inqvizi/cinecast.git
cd cinecast
npm install

# Run the Tauri desktop app in dev mode
npm run tauri dev

# Build Windows NSIS installer
npm run tauri build
```

### Pure-Rust Desktop Prototype (`egui` + `mpv`)

```bash
cd crates/cinecast-desktop
cargo test
cargo run --release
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

See [AGENTS.md](./AGENTS.md) for architecture invariants, design tokens, localization rules, and Git branching workflow.

## Privacy

CineCast does not collect, store, or transmit telemetry or personal data. It accesses the network only to:

1. Serve your room over LAN (or a Cloudflare Quick Tunnel only when you enable it).
2. Establish WebRTC P2P connections during Screen Share.
3. Check GitHub Releases for signed app updates (`latest.json`).

## Acknowledgements

Built with [Tauri v2](https://tauri.app/), [Axum](https://github.com/tokio-rs/axum), [Tokio](https://tokio.rs/), [FFmpeg](https://ffmpeg.org/), [hls.js](https://github.com/video-dev/hls.js/), [React](https://react.dev/), [Tailwind CSS v4](https://tailwindcss.com/), [Lucide](https://lucide.dev/), [egui](https://github.com/emilk/egui), [mpv](https://mpv.io/), and [cloudflared](https://github.com/cloudflare/cloudflared).

## The name

**CineCast** — *Cine* for cinema-quality local watch parties, *Cast* for instant 60 fps screen casting straight from your PC.

## License

Released under the **[MIT License](./LICENSE)**.

Copyright © 2026 Oleksandr Firko (Inqvizi).
