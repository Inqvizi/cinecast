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
| **Installer (Recommended)** | [CineCast-Setup.exe](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-Setup.exe) (auto-updating GPUI desktop, `~61 MB RAM`) |
| **Portable ZIP** | [CineCast-GPUI-Win64.zip](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-GPUI-Win64.zip) (`libmpv-2.dll` + embedded web UI) |
| **Browser viewer** | No install needed — open the host's invite link |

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
      <strong>~0.5 s</strong><br />
      <sub>live Screen Share latency</sub><br />
      <sub>desktop &amp; browser (<code>mpegts.js</code>)</sub>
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
- **Automatic cloud updates.** Quietly checks GitHub Releases (`/releases/latest`) on startup and shows an amber **Update `v0.x.x`** button with a smooth 60 fps progress animation — one click downloads `CineCast-Setup.exe`, silently upgrades (`/S`), relaunches the app, and shows an offline **What's New** dialog.
- **Zero "AI slop" UI.** Charcoal graphite palette (`#0B0C0E` / `#14161A`), one restrained amber accent (`#E5943C`), `IBM Plex Sans` + `JetBrains Mono` (`tabular-nums`), Lucide vector icons, ≥95% video viewport, and bilingual `EN / UA`.

If CineCast is useful for your movie nights, a ⭐ on GitHub helps other people find it.

## Screenshots

| Cinema Mode (Audio & Subtitles) | Screen Share Mode (60 fps & Telemetry HUD) |
| :---: | :---: |
| ![CineCast Cinema Mode](docs/screenshots/cinema-mode.jpg) | ![CineCast Screen Share Mode](docs/screenshots/screen-share.jpg) |

<p align="center"><sub>UI preview renders illustrating CineCast's Cinema Mode and Screen Share Mode layouts.</sub></p>

## Features

- **Cinema Mode (Local Files):** Drag-and-drop `.mkv`, `.mp4`, `.mov`, or `.webm` (or open via native picker). `ffprobe` inspects video, audio, and subtitle streams in `< 0.5 s`. On-demand stereo AAC transcoding handles `DTS`, `AC-3`, `TrueHD`, `FLAC`, and `Opus`.
- **High-FPS Screen Share Mode:** `getDisplayMedia` at `1080p` / `1440p @ 60 fps` with raw audio (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`). WebRTC P2P Mesh over the room WebSocket, H.264 preference, adjustable bitrate (`2–12 Mbps`), `contentHint` (`Motion` / `Detail`), Opus stereo SDP tuning, and live `getStats()` HUD.
- **Subtitles & Audio Tracks:** Embedded text subtitles extract to `.vtt`; host can upload external `.srt` / `.vtt`. Each viewer independently picks audio track, subtitle track, size (`SM` / `MD` / `LG`), and timing offset (`±0.5s`). Subtitles stay synced across `-ss` jumps.
- **VLC-Style Seeking & Resume:** Buffer bar, hover timecode preview, drag scrubbing, double-click zones (`-10s` / fullscreen / `+10s`), `Ctrl+G` jump-to-time modal, and `localStorage` auto-resume per filename.
- **Access Control & Permissions:** Rooms require `?key=<token>` or a 4-digit PIN. Mode switching, file opening, `.srt` uploads, and tunnel control are always host-only. `Play` / `Pause` / `Seek` follow the host's **Host only ↔ Everyone** toggle (enforced server-side).
- **One-Click Sharing:** Auto-detects **Tailscale**, **Radmin VPN**, **Hamachi**, **ZeroTier**, **WireGuard**, **LAN**, and **Porthole (Steam TCP port sharing)** right inside the Share panel — or spin up a temporary `trycloudflare.com` Quick Tunnel with automatic retry & `--protocol http2`. Closing CineCast terminates all spawned processes and deletes temporary HLS directories.
- **Settings & Accent Themes:** Gear icon in the top bar opens a utilitarian Settings drawer with 4 live accent presets (**Amber**, **Cobalt**, **Emerald**, **Slate**), language (`EN / UA`), bar auto-hide (`2.5s / 5s / Off`), Display Name, **Custom Domain** (1-click copy inside Share Room), Clear Recent Rooms, HW Decode (`Auto / CPU`), Buffer Cache (`32 / 64 / 128 MB`), Sync Profile (`Normal / Relaxed`), Check Updates, and What's New.
- **Per-Viewer Independence:** Volume, Mute, Fullscreen (`F`), auto-hiding top/bottom bars (`2.5 s` idle), Telemetry HUD (`H`), and language (`EN / UA`) are strictly local to each viewer.
- **Native Rust Desktop (`crates/cinecast-desktop`):** GPU-rendered **GPUI 0.3 (DirectX 11)** desktop app with in-process **`libmpv-2.dll`** (`~61 MB RAM`), embedded web UI (`rust-embed`), built-in `1.1.1.1` DoH DNS fallback for Cloudflare tunnels, **window & full-screen DXGI capture**, resolution (`720p/1080p/1440p`), FPS (`30/60`), bitrate (`4–12 Mbps`), optional host self-preview toggle (off by default to save CPU/RAM), low-latency **`MPEG-TS` live streaming** (`~0.5 s`) viewable in both the desktop app and any browser (`mpegts.js`), and an offline **What's New** dialog after upgrades.

## Architecture

```mermaid
flowchart LR
  subgraph Host["Host PC (Native GPUI Desktop — ~61 MB RAM)"]
    UI["GPUI 0.3 (DirectX 11) UI\n+ embedded libmpv-2.dll"]
    AX["Embedded Axum + Tokio Server\n(:38420 HTTP + /ws + rust-embed dist/)"]
    FF["FFmpeg / FFprobe\n(Lazy HLS, NVENC, VTT, Range 206,\nDXGI ddagrab -> RAM MPEG-TS)"]
    CF["cloudflared Quick Tunnel\n(trycloudflare.com)"]
    UPD["GitHub Releases Updater\n(/releases/latest + NSIS /S)"]
  end

  subgraph Viewers["Friends (Desktop or Browser)"]
    APP["GPUI Desktop Viewer\n(libmpv-2.dll + 1.1.1.1 DoH)"]
    WEB["Browser Viewer\n(Embedded React Build + hls.js / WebRTC)"]
  end

  UI <-->|"In-process mpsc / WS"| AX
  AX --> FF
  AX <-->|"Range 206 / RAM MPEG-TS / WS Sync"| APP
  AX <-->|"HLS / WebRTC Signaling / WS Sync"| WEB
  AX <--> CF
  CF <-->|"HTTPS / WSS"| APP
  CF <-->|"HTTPS / WSS"| WEB
  UI -.->|"1-click Update"| UPD
```

### Sync Engine

- Authoritative server state: `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- NTP-style clock offset: 3 quick WebSocket `ping` / `pong` exchanges on connect (lowest RTT wins, refreshed every 30 s).
- Drift policy: `< 0.3 s` synced (`1.0x`), `0.3–1.5 s` soft sync (`0.95x` / `1.05x`), `> 1.5 s` hard seek.
- Echo-loop guard prevents synthetic `<video>` reload events from resetting room playback to `00:00`.

## Install

- **Host (Windows 10/11 x64):** Download [`CineCast-Setup.exe`](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-Setup.exe) (39.28 MB NSIS installer, bundles `cinecast-desktop.exe` + `libmpv-2.dll` + embedded web UI) and run it. No admin rights required (per-user install to `%LOCALAPPDATA%\Programs\CineCast`).
- **Automatic tools setup (zero manual install):** On first use, CineCast automatically downloads lightweight official builds of `ffmpeg` / `ffprobe` and `cloudflared` into `%LOCALAPPDATA%\Programs\CineCast\bin` in the background (existing `PATH` or `CINECAST_*` overrides are reused if present). Downloaded tools persist across app updates.
- **Friends (Browser):** Just open the invite link — nothing to install.
- **Friends (Desktop App):** Download `CineCast-Setup.exe` or `CineCast-GPUI-Win64.zip` from GitHub Releases for native `~61 MB RAM` DirectX 11 playback with zero transcoding and low-latency screen share.

CineCast checks GitHub Releases (`/releases/latest`) in the background on startup and displays an amber **Update `v0.x.x`** button in the top bar when a new version is available — one click downloads `CineCast-Setup.exe` with a smooth 60 fps progress animation, performs a silent `/S` upgrade, automatically relaunches the app, and shows an offline **What's New** summary.

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Space` / `K` (`Л`) | Play / Pause (Cinema Mode) |
| `←` / `→` | Seek `-5s` / `+5s` (`Shift`: `±30s`, `Ctrl`: `±60s`) |
| `J` (`О`) / `L` (`Д`) | Seek `-10s` / `+10s` (Cinema Mode) |
| `↑` / `↓` | Local volume `+5%` / `-5%` |
| `M` (`Ь`) | Mute / Unmute local audio |
| `F` (`А`) | Toggle fullscreen (local) |
| `H` (`Р`) | Toggle Room Telemetry HUD |
| `Ctrl+A` / `C` / `X` / `V` | Select all / copy / cut / paste in input fields |

*(Works on both English and Ukrainian keyboard layouts.)*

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
<p>It is the primary native Rust desktop app built with <strong>GPUI 0.3 (DirectX 11)</strong> and in-process <strong><code>libmpv-2.dll</code></strong> rendering directly to GPU textures (<code>~61 MB RAM</code>, zero child windows, zero black screens). It embeds the React web UI via <code>rust-embed</code>, includes built-in <code>1.1.1.1</code> DoH fallback for Cloudflare tunnels, live <code>MPEG-TS</code> screen capture (<code>ddagrab</code>/<code>gdigrab</code>) viewable in both desktop and browsers (<code>mpegts.js</code>), and 1-click GitHub Releases auto-updates.</p>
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
npm run build   # builds dist/ embedded into cinecast-server via rust-embed

# Build and run the native GPUI desktop app
cargo build --release --manifest-path crates/cinecast-desktop/Cargo.toml
# Place libmpv-2.dll next to crates/cinecast-desktop/target/release/cinecast-desktop.exe
```

### Build Windows Installer (`NSIS`)

```powershell
makensis installer/cinecast.nsi   # outputs release/CineCast-Setup.exe
```

### Verification Gates (CI)

```bash
npm run check:i18n   # en.json ↔ uk.json key parity
npm run typecheck    # tsc --noEmit
npm run build        # production Vite bundle

cargo fmt --manifest-path crates/cinecast-server/Cargo.toml --check
cargo clippy --manifest-path crates/cinecast-server/Cargo.toml -- -D warnings
cargo test --manifest-path crates/cinecast-server/Cargo.toml

cargo clippy --manifest-path crates/cinecast-desktop/Cargo.toml -- -D warnings
cargo test --manifest-path crates/cinecast-desktop/Cargo.toml
```

See [AGENTS.md](./AGENTS.md) for architecture invariants, design tokens, localization rules, and Git branching workflow.

## Privacy

CineCast does not collect, store, or transmit telemetry or personal data. It accesses the network only to:

1. Serve your room over LAN (or a Cloudflare Quick Tunnel only when you enable it).
2. Establish WebRTC P2P connections when using Browser Screen Share.
3. Resolve `*.trycloudflare.com` via Cloudflare DoH (`1.1.1.1`) if your ISP DNS fails.
4. Check GitHub Releases (`/releases/latest`) for app updates.

## Acknowledgements

Built with [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), [libmpv](https://mpv.io/), [Axum](https://github.com/tokio-rs/axum), [Tokio](https://tokio.rs/), [FFmpeg](https://ffmpeg.org/), [hls.js](https://github.com/video-dev/hls.js/), [React](https://react.dev/), [Tailwind CSS v4](https://tailwindcss.com/), [Lucide](https://lucide.dev/), [rust-embed](https://github.com/pyrossh/rust-embed), [NSIS](https://nsis.sourceforge.io/), and [cloudflared](https://github.com/cloudflare/cloudflared).

## The name

**CineCast** — *Cine* for cinema-quality local watch parties, *Cast* for instant 60 fps screen casting straight from your PC.

## License

Released under the **[MIT License](./LICENSE)**.

Copyright © 2026 Oleksandr Firko (Inqvizi).
