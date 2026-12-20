# AGENTS.md — CineCast Engineering Contract

> Authoritative architecture, coding, UI/UX, localization, and SDLC rules for **CineCast** (Hybrid Tauri v2 Desktop Host + Embedded Axum Web Watch Party & High-FPS Screen Share). Every contributor and AI agent must follow these rules without exception.

---

## 1. Project Identity & Architecture

- **Product:** **CineCast** (`cinecast`) — local VLC-like desktop host app with an embedded HTTP/WebSocket server so friends can watch together in their browser via a link while staying in Discord voice chat.
- **Stack:**
  - **Desktop Host & Backend:** **Tauri v2 (Rust)** with an embedded **Axum + Tokio** HTTP/WebSocket server.
  - **Shared Frontend:** **React + TypeScript + Vite + Tailwind CSS v4 + Lucide (`lucide-react`) + `hls.js` + `i18next`**.
  - **Single-UI Delivery:** The same React build renders inside the host's Tauri WebView2 window and is served statically over HTTP by Axum to browser viewers.
- **Host vs. Viewer Boundaries:**
  - **Host (Tauri WebView2):** Authenticates via a local host token provided over Tauri IPC; loads local media via native `on_drag_drop_event` or `tauri-plugin-dialog`; controls room access policy, mode switching, and Cloudflare tunnel lifecycle.
  - **Viewers (Web Browser):** Connect via LAN URL or Cloudflare Quick Tunnel URL; authenticate via URL token (`?key=<token>`) or 4-digit room PIN.

### Two Modes in One Room

1. **Cinema Mode (Local File Playback)**
   - Drag-and-drop `.mkv` / `.mp4` into the Tauri window (or open via native file picker).
   - `ffprobe` inspects container and stream metadata, exposed at `GET /api/media/info`.
   - `ffmpeg` serves a dynamic HLS Master Playlist (`/hls/master.m3u8`):
     - Video stream is remuxed losslessly (`-c:v copy`).
     - Each audio stream is exposed as an independent HLS `AUDIO` group (`-c:a aac -ac 2 -b:a 192k`), transcoded **on demand** per requested track.
     - Embedded text subtitles are extracted to `.vtt`.
     - External `.srt` files can be drag-and-dropped / uploaded, converted to `.vtt`, and adjusted locally by font size and timing offset (`±0.5s`).
   - Switching audio tracks and subtitles is **strictly per-viewer** and must never disrupt room sync.

2. **Screen Share Mode (High-FPS)**
   - Uses `getDisplayMedia` configured for `1080p` / `1440p` at `60fps` with raw audio constraints:
     - `echoCancellation: false`
     - `noiseSuppression: false`
     - `autoGainControl: false`
   - WebRTC **P2P Mesh** with signaling multiplexed over the existing room WebSocket.
   - `RTCRtpSender` encoding unlocks `maxBitrate` to `8–12 Mbps` with `degradationPreference: 'maintain-framerate'`.
   - Configurable `MediaStreamTrack.contentHint` (`motion` | `detail`).
   - Opus stereo SDP tuning for clean game/media audio.
   - Live telemetry via `RTCPeerConnection.getStats()`.

### Sync Engine Contract

- **Authoritative Server State:** `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- **Clock Offset (NTP-style):** Client sends 3 quick WebSocket `ping`/`pong` exchanges on connect (picking the lowest-RTT sample) and refreshes every 30s.
- **Drift Policy:**
  - `|drift| < 0.3s` — synced (`playbackRate = 1.0`).
  - `0.3s ≤ |drift| ≤ 1.5s` — soft sync (`playbackRate = 0.95` or `1.05`).
  - `|drift| > 1.5s` — hard seek to projected authoritative time.
- **Echo-Loop Guard:** All playback changes originating from server sync messages must execute under an explicit `isRemoteUpdate` guard so local `<video>` event listeners never re-broadcast remote state.

### Access Control

- Room access requires either a valid URL `?key=<token>` or matching 4-digit room PIN.
- Host toggle: **Everyone can control** vs. **Host only** (play/pause/seek/mode enforcement happens server-side, never client-only).

---

## 2. Rust, Tokio, Axum & Tauri v2 Standards

- **Toolchain & Style:** Rust edition `2021`, `rustfmt` (`max_width = 100`, 4-space indent), zero warnings under `cargo clippy -- -D warnings`.
- **Async Discipline:**
  - Never hold `tokio::sync::RwLock` or `tokio::sync::Mutex` guards across `.await` points.
  - Never call `std::thread::sleep` inside async tasks; use `tokio::time`.
  - Prefer Tokio channels (`mpsc`, `broadcast`, `watch`) and `CancellationToken` for task coordination.
  - Bound concurrency and avoid unbounded task spawning.
- **Error Handling:**
  - Define typed domain errors with `thiserror` (`AppError` implementing Axum `IntoResponse`).
  - No `.unwrap()` or `.expect()` in HTTP/WS handlers, IPC commands, or child-process managers.
- **Child Process & Temp Cache Invariant:**
  - All `ffmpeg`, `ffprobe`, and `cloudflared` processes must be tracked by a central process registry with `kill_on_drop(true)` and cancelled via `CancellationToken`.
  - On Tauri `RunEvent::ExitRequested` / `RunEvent::Exit`, explicitly terminate every tracked child process and recursively remove temporary HLS segment directories (`<temp>/cinecast-<session_id>`).
  - Clean up stale media temp directories whenever switching Cinema Mode files.
- **Binary Resolution Order:**
  1. Bundled Tauri sidecar / resource directory
  2. Explicit environment override (`CINECAST_FFMPEG`, `CINECAST_FFPROBE`, `CINECAST_CLOUDFLARED`)
  3. System `PATH`
- **Tauri v2 Capabilities:** Declare all permissions explicitly in `src-tauri/capabilities/default.json` (never use Tauri v1 allowlists). Configure CORS carefully for local WebView-to-Axum requests.

---

## 3. Frontend & UI/UX Standards (Zero "AI Slop")

- **Aesthetic Stance:** *Utilitarian Precision Media Console* — inspired by `mpv`, `IINA`, and `Linear`. Function, legibility, and video dominance come first.
- **Color System (Tailwind v4 `@theme` CSS variables):**
  - Background: `#0B0C0E`
  - Surface: `#14161A`
  - Elevated surface: `#1C1F26`
  - Borders: `1px solid rgba(255, 255, 255, 0.08)` (default), `rgba(255, 255, 255, 0.16)` (active/focus)
  - Text: `#EDEDEF` (primary), `#9499A6` (secondary), `#5E6472` (muted)
  - Single restrained accent: warm amber `#E5943C` (hover `#F0A44E`)
  - Status indicators only: `#22C55E` (synced/ok), `#EAB308` (buffering/soft-sync), `#EF4444` (error/drift)
- **Typography:**
  - UI Chrome: `'IBM Plex Sans'` (do **not** default to Inter, Roboto, or generic system SaaS stacks).
  - Live Metrics: `'JetBrains Mono'` / `'IBM Plex Mono'` with `font-variant-numeric: tabular-nums` for **all** dynamic readouts (timecode, duration, FPS, bitrate, ping ms, sync drift, room PIN).
- **Border Radius Cap:** `4px–6px` (`rounded` / `rounded-md`). Crisp edges over pillowy cards.
- **Strictly Forbidden:**
  - Purple, violet, or neon gradients
  - Decorative emojis anywhere in UI chrome, buttons, badges, or toasts
  - Oversized rounded cards (`rounded-2xl` or larger)
  - Heavy drop shadows or glow halos
  - Marketing hero sections or unnecessary glassmorphism
- **Viewport & Controls:**
  - **≥ 95% of the viewport is video.**
  - Top bar and bottom transport bar auto-hide after `2.5s` of mouse inactivity during active playback.
  - Use **Lucide** vector icons exclusively (`strokeWidth={1.75}`).
  - Independent local volume slider + quick Mute per viewer (to balance against Discord voice chat).
  - Toggleable compact corner HUD displaying:
    - Participant list with sync/buffering status & ping (`ms`)
    - Live stream telemetry (e.g., `1080p · 60fps · 9.2 Mbps`)
  - Two-column player track popover: `Audio` | `Subtitles` (including external `.srt` drop/upload, font size, and `±0.5s` offset).

---

## 4. Localization (i18n) Rules

- **Engine:** `i18next` + `react-i18next` with typed JSON dictionaries:
  - `src/i18n/locales/en.json`
  - `src/i18n/locales/uk.json`
- **Language Detection & Persistence:**
  - Auto-detect browser/OS language (`uk*` → `uk`, otherwise `en`).
  - Provide a compact `EN / UA` toggle in the header/settings, persisted in `localStorage` under `cinecast.lang`.
- **Zero Hardcoded Strings:**
  - Every UI label, button, tooltip, placeholder, toast, HUD status, keyboard shortcut description, and error message must use translation keys (`t(...)`).
  - Both `en.json` and `uk.json` must maintain **100% key parity**; CI/pre-merge checks must fail on missing or extra keys.
- **Formatting:** Use `Intl` APIs for locale-aware numbers/dates where applicable.

---

## 5. SDLC, Git Workflow & CI Gates

- **Branching Strategy:**
  - `main` — stable releases only.
  - `develop` — integration branch.
  - Feature branches created off `develop` (use isolated Git worktrees where appropriate):
    1. `chore/init-monorepo-tauri` — Tauri v2 + Axum + React/Vite/Tailwind v4 + i18n + `AGENTS.md` + CI.
    2. `feat/ws-sync-engine` — WebSocket hub, NTP clock offset, state-based sync + Soft Sync (`playbackRate`).
    3. `feat/webrtc-screenshare` — High-FPS Screen Share (WebRTC P2P Mesh, 1080p/1440p 60fps, 8–12 Mbps, raw audio, `contentHint`, telemetry).
    4. `feat/media-hls-tracks` — Cinema Mode (`ffprobe`, dynamic HLS `-c:v copy`, on-demand `aac` audio groups, `.vtt` subtitles + `.srt` upload & offset).
    5. `feat/tunnel-and-packaging` — `cloudflared` tunnel integration, one-click Copy Link, automatic temp cache cleanup on exit.
    6. `docs/readme-and-guides` — polished `README.md` (EN), `README.uk.md` (UA), Mermaid architecture diagram, usage guides & troubleshooting.
- **Commit Convention:** Conventional Commits (`feat:`, `fix:`, `chore:`, `docs:`, `refactor:`, `test:`).
- **Pre-Merge Verification Gate (Local & `.github/workflows/ci.yml`):**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo test`
  - `npm run typecheck`
  - `npm run build`
  - i18n key-parity check (`en.json` ↔ `uk.json`)
- Every feature branch must pass all gates before merging into `develop`.
