<div align="center">
  <img src="src-tauri/icons/128x128.png" width="72" height="72" alt="CineCast Logo" />
  <h1>CineCast</h1>
  <p><strong>Локальний десктоп-хост для спільного перегляду фільмів та 60fps стріму екрана — без акаунтів, без хмари, працює в браузері.</strong></p>
  <p>
    <a href="https://github.com/Inqvizi/cinecast/releases/latest">
      <img src="https://img.shields.io/github/v/release/Inqvizi/cinecast?style=flat-square&color=E5943C" alt="Останній реліз" />
    </a>
    <a href="https://github.com/Inqvizi/cinecast/actions/workflows/ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/Inqvizi/cinecast/ci.yml?style=flat-square&label=CI" alt="Статус CI" />
    </a>
    <a href="./LICENSE">
      <img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="Ліцензія MIT" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-informational?style=flat-square" alt="Windows" />
    <img src="https://img.shields.io/badge/stack-Rust%20%7C%20Tauri%20v2%20%7C%20React-222222?style=flat-square" alt="Стек" />
  </p>
  <p>
    <a href="./README.md">English</a> &nbsp;·&nbsp; <strong>Українська</strong>
  </p>
</div>

---

**CineCast** — безкоштовний open-source десктоп-застосунок (Tauri v2 + вбудований Axum-сервер), який дозволяє дивитися локальні фільми як у VLC або транслювати екран у `1080p / 1440p @ 60fps`, поки друзі підключаються за одним посиланням у браузері або десктоп-апці — залишаючи голосовий чат у Discord.

## Чому CineCast

- **Локально та приватно:** **0 акаунтів, 0 реклами, 0 телеметрії.** Фільми нікуди не заливаються — стрімінг іде прямо з твого ПК через LAN або тимчасовий Cloudflare Quick Tunnel.
- **Миттєвий стрибок на будь-яку годину:** лінивий HLS із `ffmpeg` input seeking (`-ss` перед `-i`) — клікай на `02:30:00` або тисни `Ctrl+G`, і рендер стартує прямо з цієї секунди за ~1–2 с.
- **Підтримка різних кодеків:** миттєвий `-c:v copy` для H.264; автопідбір GPU/CPU енкодера (`h264_nvenc` → `h264_amf` → `h264_qsv` → `libx264`) для HEVC / AV1 / VP9; транскод будь-якого аудіо (`DTS`, `AC-3`, `TrueHD`, `FLAC`, `Opus`) у стерео AAC на вимогу.
- **Хмарні автооновлення:** вбудований `tauri-plugin-updater` перевіряє підписані релізи на GitHub Releases — друзі оновлюються в 1 клік без повторного пересилання інсталятора.
- **Строгий темний UI:** графітова консоль (`#0B0C0E` / `#14161A`), один теплий бурштиновий акцент (`#E5943C`), моноширинні `tabular-nums` метрики, ≥95% відео, автоприховування панелей (`2.5с`), мови `EN / UA`.

---

## Скріншоти

| Режим «Кіно» (Аудіо та субтитри) | Стрім екрана 60fps та HUD телеметрії |
| :---: | :---: |
| ![CineCast Режим Кіно](docs/screenshots/cinema-mode.png) | ![CineCast Режим Екран](docs/screenshots/screen-share.png) |

<p align="center"><sub>Прев'ю інтерфейсу режимів «Кіно» та «Екран».</sub></p>

---

## Завантаження та безпека

Офіційні збірки для Windows поширюються **лише** через:
- **[GitHub Releases](https://github.com/Inqvizi/cinecast/releases/latest)** (`CineCast_x.y.z_x64-setup.exe`)
- Або напряму з запущеного CineCast хоста через кнопку **`Десктоп-аппка`** у верхній панелі (`/api/download/desktop`).

> [!NOTE]
> Інсталятор збирається через GitHub Actions без платного EV-сертифіката. Якщо Windows SmartScreen покаже попередження про невідомого видавця — натисни **«Детальніше» → «Виконати в будь-якому разі»**.

---

## Два режими в одній кімнаті

| Режим | Як працює |
| --- | --- |
| **Кіно** | Перетягування `.mkv` / `.mp4` / `.mov` / `.webm` (або системний вибір файлу). `ffprobe` зчитує потоки за `<0.5с`. Лінивий HLS запускає `ffmpeg` лише на вимогу: H.264 ремукситься без втрат (`-c:v copy`), а HEVC/AV1/VP9 автоматично перекодовується на GPU (`h264_nvenc`). Вбудовані субтитри витягуються в `.vtt`, зовнішні `.srt`/`.vtt` додає хост. Є `Ctrl+G` та автозапам'ятовування позиції (`localStorage`). |
| **Екран** | `getDisplayMedia` у `1080p` / `1440p @ 60fps` із чистим звуком (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`). WebRTC P2P Mesh через WebSocket, пріоритет апаратного H.264, бітрейт `2–12 Mbps`, `contentHint` (`Рух` / `Деталізація`), Opus stereo SDP і живий HUD телеметрії `getStats()`. |

### Розподіл прав

| Рівень | Дії |
| --- | --- |
| **Лише хост (завжди)** | Перемикання `Кіно` ↔ `Екран`, відкриття файлів, завантаження `.srt`/`.vtt`, запуск/зупинка Cloudflare Tunnel, політика керування. |
| **За перемикачем (`Лише хост` ↔ `Усі`)** | `Play` / `Pause` / `Seek` (перевіряється на сервері). |
| **Завжди локально для кожного** | Гучність і `Mute`, повний екран (`F`), показ/ховання панелей (`2.5с`), аудіодоріжка, субтитри, розмір (`SM`/`MD`/`LG`) та зсув `±0.5s`, `HUD` (`H`), мова (`EN / UA`). |

---

## Архітектура

```mermaid
flowchart LR
  subgraph Host["ПК хоста (Tauri v2 Desktop)"]
    UI["React + TS + Vite + Tailwind v4\n(WebView2 інтерфейс хоста)"]
    AX["Вбудований Axum + Tokio сервер\n(:38420 HTTP + /ws)"]
    FF["FFmpeg / FFprobe\n(Lazy HLS, NVENC, VTT, Range 206)"]
    CF["cloudflared Quick Tunnel\n(trycloudflare.com)"]
    UPD["GitHub Releases Updater\n(latest.json + minisign)"]
  end

  subgraph Viewers["Друзі (браузер або десктоп-аппка)"]
    WEB["Браузерний глядач\n(Той самий React-білд + hls.js)"]
    APP["Десктоп-глядач\n(Вхід за лінком або PIN)"]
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
  UI -.->|"Підписані автооновлення"| UPD
```

### Синхронізація
- Сервер зберігає авторитетний стан: `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- Клієнт виконує 3 швидкі NTP-пінги при вході (та кожні 30 с).
- Політика розсинхрону: `<0.3с` — ок (`1.0x`), `0.3–1.5с` — м'яка синхронізація (`0.95x` / `1.05x`), `>1.5с` — точний `seek`.
- При закритті програми всі дочірні процеси (`ffmpeg`, `cloudflared`) зупиняються, а тимчасові HLS-директорії видаляються. На Windows консолі сховані (`CREATE_NO_WINDOW`).

---

## Гарячі клавіші

| Клавіша | Дія |
| --- | --- |
| `Space` / `K` | Відтворити / Пауза (режим «Кіно») |
| `←` / `→` | Перемотати `-5с` / `+5с` (`Shift`: `±30с`, `Ctrl`: `±60с`) |
| `J` / `L` | Перемотати `-10с` / `+10с` |
| `Ctrl+G` | Перейти до точного часу (`1:45:00`, `ХХ:СС` або секунди) |
| `↑` / `↓` | Локальна гучність `+5%` / `-5%` |
| `M` | Mute / Unmute (локально) |
| `F` | Повний екран (локально) |
| `H` | Показати / приховати HUD телеметрії |
| Подвійний клік | Зліва: `-10с` · По центру: Fullscreen · Справа: `+10с` |

---

## Швидкий старт (для розробки)

### Вимоги
- **Node.js** `20+` та `npm`
- **Rust** (`rustup`, stable toolchain із `clippy` і `rustfmt`)
- **FFmpeg & FFprobe** у `PATH` (або `CINECAST_FFMPEG` / `CINECAST_FFPROBE`)
- **cloudflared** у `PATH` (опціонально, для публічних тунелів; або `CINECAST_CLOUDFLARED`)
- **Windows:** Visual Studio Build Tools (MSVC) + WebView2 Runtime

```bash
git clone https://github.com/Inqvizi/cinecast.git
cd cinecast
npm install

# Запуск у режимі розробки
npm run tauri dev

# Збірка Windows NSIS інсталятора
npm run tauri build
```

### Перевірки (CI-гейти)

```bash
npm run check:i18n   # паритет ключів en.json ↔ uk.json
npm run typecheck    # tsc --noEmit
npm run build        # прод-збірка Vite

cd src-tauri
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

---

## Усунення несправностей

- **Друзі в LAN не можуть підключитись:** дозвольте `cinecast.exe` (або TCP-порт `38420`) у брандмауері Windows для приватних мереж.
- **`ffmpeg not found` / `cloudflared not found`:** перевірте `ffmpeg -version`, `cloudflared --version` у терміналі або задайте `CINECAST_FFMPEG`, `CINECAST_FFPROBE`, `CINECAST_CLOUDFLARED`.
- **Тунель зависає на `Запуск...`:** перевірте, чи VPN або фаєрвол не блокує вихідний HTTPS/QUIC.
- **Немає звуку у Screen Share:** увімкніть *«Поділитися системним звуком»* у вікні захоплення. Прев'ю у хоста навмисно вимкнене проти луни.
- **Експериментальний чистий Rust-клієнт:** прототип на `egui` + вбудованому `mpv --wid=<HWND>` лежить в окремій незмердженій гілці `exp/rust-desktop-libmpv` (`crates/cinecast-desktop/`).

---

## Внесок та правила

Дивіться [AGENTS.md](./AGENTS.md) — архітектура, дизайн-токени, правила i18n та Git-воркфлоу.

## Ліцензія

Поширюється під ліцензією **[MIT License](./LICENSE)** © 2026 Oleksandr Firko (Inqvizi).
