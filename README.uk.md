<div align="center">
  <img src="src-tauri/icons/128x128.png" width="72" height="72" alt="CineCast Logo" />
  <h1>CineCast</h1>
  <p>Локальний десктоп-хост для спільного перегляду фільмів та стріму екрана 60 fps.<br />Стрім із власного ПК, перегляд у будь-якому браузері або десктоп-апці.</p>
  <p>
    <a href="./README.md">English</a> &nbsp;·&nbsp; <strong>Українська</strong>
  </p>
</div>

## Завантаження

| | x64 (Windows 10/11) |
| --- | --- |
| **Інсталятор (Рекомендовано)** | [CineCast-Setup.exe](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-Setup.exe) (GPUI десктоп із автооновленням, `~61 МБ RAM`) |
| **Portable ZIP** | [CineCast-GPUI-Win64.zip](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-GPUI-Win64.zip) (`libmpv-2.dll` + вшитий веб-інтерфейс) |
| **Браузерний глядач** | Встановлювати не потрібно — просто відкрий посилання-запрошення |

Не впевнений, що качати друзям? Запускати CineCast обов'язково **лише хосту** — друзі можуть дивитися прямо в браузері (без встановлення!) або розпакувати `CineCast-GPUI-Win64.zip` для нативного DirectX 11 перегляду (**~62 МБ RAM**, без транскоду й із низьколатентним стрімом екрана).

[Усі релізи](https://github.com/Inqvizi/cinecast/releases) · [Встановлення](#встановлення) · [Гарячі клавіші](#гарячі-клавіші) · [Збірка з вихідного коду](#збірка-з-вихідного-коду)

> [!IMPORTANT]
> **CineCast** публікується лише тут, на [GitHub Releases](https://github.com/Inqvizi/cinecast/releases) (або роздається напряму запущеним хостом через кнопку **Десктоп-апка** за адресою `/api/download/desktop`). Інші сайти не мають до мене жодного стосунку.
>
> Інсталятор збирається через GitHub Actions без платного EV-сертифіката підпису, тому **Windows SmartScreen** може показати попередження при першому запуску — натисни **«Детальніше» → «Виконати в будь-якому разі»**. CineCast ніколи не вимагає прав адміністратора для роботи.

<br />

<table>
  <tr>
    <td align="center" width="25%">
      <strong>~62 МБ</strong><br />
      <sub>RAM нативного GPUI клієнта</sub><br />
      <sub>DirectX 11 + вшитий <code>libmpv-2.dll</code></sub>
    </td>
    <td align="center" width="25%">
      <strong>~0.5 с</strong><br />
      <sub>затримка Screen Share</sub><br />
      <sub>десктоп і браузер (<code>mpegts.js</code>)</sub>
    </td>
    <td align="center" width="25%">
      <strong>60 fps</strong><br />
      <sub>DXGI <code>ddagrab</code> та WebRTC</sub><br />
      <sub>720p / 1080p / 1440p · вибір вікна</sub>
    </td>
    <td align="center" width="25%">
      <strong>0</strong><br />
      <sub>акаунтів, реклами чи телеметрії</sub><br />
      <sub>безкоштовно й open source (MIT)</sub>
    </td>
  </tr>
</table>

## Чому CineCast

- **Файли не покидають твій ПК.** Фільми нікуди не заливаються. CineCast піднімає легкий вбудований Axum-сервер і роздає відео по LAN або через тимчасовий Cloudflare Quick Tunnel — голос залишається в Discord.
- **Без очікування по 15 хвилин.** Лінивий HLS запускає `ffmpeg` лише коли це реально потрібно. H.264 ремукситься без втрат (`-c:v copy`); HEVC, AV1 та VP9 автоматично перекодовуються на GPU (`h264_nvenc` → `h264_amf` → `h264_qsv` → `libx264`).
- **Миттєвий стрибок на `02:30:00`.** Клікай у будь-яке місце таймлайну або тисни `Ctrl+G`. CineCast зупиняє попередній `ffmpeg` і перезапускає його з input seeking (`-ss` перед `-i`), тож перехід на 2-гу годину займає ~1–2 секунди.
- **Створено для живих кіновечорів.** Локальна гучність і mute (під баланс із Discord), локальний повний екран, незалежні аудіодоріжки та субтитри, а також серверне обмеження прав, щоб ніхто випадково не поставив паузу чи не перемкнув режим.
- **Хмарні автооновлення.** Тихо перевіряє GitHub Releases (`/releases/latest`) при старті й показує кнопку **Update `v0.x.x`** із плавною 60 fps анімацією — один клік скачує `CineCast-Setup.exe`, тихо оновлює (`/S`), перезапускає апку й показує офлайн-вікно **«Що нового»**.
- **Строгий темний UI без «AI slop».** Графітова консоль (`#0B0C0E` / `#14161A`), один теплий бурштиновий акцент (`#E5943C`), `IBM Plex Sans` + `JetBrains Mono` (`tabular-nums`), векторні іконки Lucide, ≥95% екрана під відео, `EN / UA`.

Якщо CineCast став у пригоді для твоїх кіновечорів, ⭐ на GitHub допоможе іншим знайти проєкт.

## Скріншоти

| Режим «Кіно» (Аудіо та субтитри) | Стрім екрана 60 fps та HUD телеметрії |
| :---: | :---: |
| ![CineCast Режим Кіно](docs/screenshots/cinema-mode.jpg) | ![CineCast Режим Екран](docs/screenshots/screen-share.jpg) |

<p align="center"><sub>Прев'ю інтерфейсу режимів «Кіно» та «Екран».</sub></p>

## Можливості

- **Режим «Кіно» (локальні файли):** перетягування `.mkv`, `.mp4`, `.mov`, `.webm` (або вибір файлу). `ffprobe` зчитує потоки за `< 0.5 с`. Транскодування будь-якого аудіо (`DTS`, `AC-3`, `TrueHD`, `FLAC`, `Opus`) у стерео AAC на вимогу.
- **Стрім екрана 60 fps:** `getDisplayMedia` у `1080p` / `1440p @ 60 fps` із чистим звуком (`echoCancellation: false`, `noiseSuppression: false`, `autoGainControl: false`). WebRTC P2P Mesh через WebSocket, пріоритет H.264, бітрейт `2–12 Mbps`, `contentHint` (`Рух` / `Деталізація`), Opus stereo SDP і живий HUD телеметрії `getStats()`.
- **Субтитри й аудіодоріжки:** вбудовані текстові субтитри витягуються у `.vtt`; хост може завантажити зовнішні `.srt` / `.vtt`. Кожен глядач незалежно обирає доріжку, субтитри, розмір (`SM` / `MD` / `LG`) та зсув `±0.5 с`. Субтитри не збиваються після `-ss` стрибків.
- **Перемотування як у VLC і автопродовження:** смуга буфера, прев'ю часу при наведенні, подвійний клік (`-10 с` / весь екран / `+10 с`), модалка `Ctrl+G` і збереження позиції в `localStorage` для кожного файлу.
- **Доступ і права:** вхід за `?key=<token>` або 4-значним PIN. Перемикання режимів, відкриття файлів, завантаження `.srt` і керування тунелем — завжди лише у хоста. `Play` / `Pause` / `Seek` підпорядковуються перемикачу **Лише хост ↔ Усі** (перевіряється на сервері).
- **Поділитися в 1 клік:** автоматично визначає **Tailscale**, **Radmin VPN**, **Hamachi**, **ZeroTier**, **WireGuard**, **LAN** і **Porthole (Steam проксі TCP-порту)** прямо у вікні **Посилання** — або піднімає тимчасовий `trycloudflare.com` Quick Tunnel з авто-retry та `--protocol http2`. При закритті всі процеси коректно завершуються, а тимчасові HLS-файли видаляються.
- **Налаштування й теми акценту:** іконка шестерні у верхній панелі відкриває компактну панель із 4 темами акценту (**Бурштин**, **Кобальт**, **Смарагд**, **Графіт**), мовою (`EN / UA`), автоприховуванням панелей (`2.5s / 5s / Вимк.`), ім'ям, **власним доменом** (копіювання в 1 клік у Share Room), очищенням історії кімнат, HW Decode (`Авто / CPU`), буфером відео (`32 / 64 / 128 MB`), профілем синхронізації (`Normal / Relaxed`), перевіркою оновлень і «Що нового».
- **Повна локальна незалежність:** гучність, Mute, повний екран (`F`), автоприховування верхньої/нижньої панелі (`2.5 с`), HUD (`H`) і мова (`EN / UA`) діють лише локально у кожного глядача.
- **Нативний Rust-десктоп (`crates/cinecast-desktop`):** GPU-рендер **GPUI 0.3 (DirectX 11)** із вбудованим **`libmpv-2.dll`** (`~61 МБ RAM`), вшитим веб-інтерфейсом (`rust-embed`), вбудованим `1.1.1.1` DoH для Cloudflare-тунелів, **вибором вікна або всього екрана (DXGI)**, якістю (`720p/1080p/1440p`), FPS (`30/60`), бітрейтом (`4–12 Mbps`), опційним прев'ю у хоста (вимкнене за замовчуванням для економії CPU/RAM), прямою **`MPEG-TS` трансляцією** (`~0.5 с` затримки) для десктопу й браузера (`mpegts.js`) та офлайн-вікном **«Що нового»** після оновлень.

## Архітектура

```mermaid
flowchart LR
  subgraph Host["ПК хоста (Нативний GPUI Десктоп — ~61 МБ RAM)"]
    UI["GPUI 0.3 (DirectX 11) UI\n+ вбудований libmpv-2.dll"]
    AX["Вбудований Axum + Tokio сервер\n(:38420 HTTP + /ws + rust-embed dist/)"]
    FF["FFmpeg / FFprobe\n(Lazy HLS, NVENC, VTT, Range 206,\nDXGI ddagrab -> RAM MPEG-TS)"]
    CF["cloudflared Quick Tunnel\n(trycloudflare.com)"]
    UPD["GitHub Releases Updater\n(/releases/latest + NSIS /S)"]
  end

  subgraph Viewers["Друзі (десктоп або браузер)"]
    APP["GPUI Десктоп-глядач\n(libmpv-2.dll + 1.1.1.1 DoH)"]
    WEB["Браузерний глядач\n(Вшитий React-білд + hls.js / WebRTC)"]
  end

  UI <-->|"In-process mpsc / WS"| AX
  AX --> FF
  AX <-->|"Range 206 / RAM MPEG-TS / WS Sync"| APP
  AX <-->|"HLS / WebRTC Signaling / WS Sync"| WEB
  AX <--> CF
  CF <-->|"HTTPS / WSS"| APP
  CF <-->|"HTTPS / WSS"| WEB
  UI -.->|"Оновлення в 1 клік"| UPD
```

### Двигун синхронізації

- Авторитетний стан сервера: `{ mode, isPlaying, mediaTime, serverTimestampMs, mediaRevision, hostOnlyControl }`.
- NTP-зсув годинника: 3 швидкі `ping` / `pong` обміни при підключенні (мінімальний RTT, оновлення кожні 30 с).
- Політика розсинхрону: `< 0.3 с` — синхронізовано (`1.0x`), `0.3–1.5 с` — м'яка корекція (`0.95x` / `1.05x`), `> 1.5 с` — точний `seek`.
- Захист від луни (echo-loop guard) не дає синтетичним подіям перезавантаження `<video>` скидати час кімнати на `00:00`.

## Встановлення

- **Хост (Windows 10/11 x64):** завантаж [`CineCast-Setup.exe`](https://github.com/Inqvizi/cinecast/releases/download/v0.2.18/CineCast-Setup.exe) (`39.28 MB` NSIS інсталятор, включає `cinecast-desktop.exe` + `libmpv-2.dll` + вшитий веб-інтерфейс) і запусти. Права адміністратора не потрібні (встановлення в `%LOCALAPPDATA%\Programs\CineCast`).
- **Автоматичне встановлення утиліт (без ручного налаштування):** при першому використанні CineCast сам у фоні завантажує компактні офіційні білди `ffmpeg` / `ffprobe` та `cloudflared` у `%LOCALAPPDATA%\Programs\CineCast\bin` (якщо вони вже є в `PATH` або `CINECAST_*`, використовуються наявні). Завантажені утиліти не перекачуються при оновленні апки.
- **Друзі (браузер):** просто відкривають посилання — ставити нічого не треба.
- **Друзі (десктоп-апка):** качають `CineCast-Setup.exe` або `CineCast-GPUI-Win64.zip` із GitHub Releases для нативного `~61 МБ RAM` DirectX 11 перегляду без транскоду та низьколатентного стріму екрана.

CineCast тихо перевіряє GitHub Releases (`/releases/latest`) при старті й показує бурштинову кнопку **Update `v0.x.x`** у верхній панелі, коли виходить нова версія — один клік скачує `CineCast-Setup.exe` із плавною 60 fps анімацією, тихо оновлює (`/S`), автоматично перезапускає апку й показує офлайн-зведення **«Що нового»**.

## Гарячі клавіші

| Клавіша | Дія |
| --- | --- |
| `Space` / `K` (`Л`) | Відтворити / Пауза (режим «Кіно») |
| `←` / `→` | Перемотати `-5 с` / `+5 с` (`Shift`: `±30 с`, `Ctrl`: `±60 с`) |
| `J` (`О`) / `L` (`Д`) | Перемотати `-10 с` / `+10 с` (режим «Кіно») |
| `↑` / `↓` | Локальна гучність `+5%` / `-5%` |
| `M` (`Ь`) | Mute / Unmute (локально) |
| `F` (`А`) | Повний екран (локально) |
| `H` (`Р`) | Показати / приховати HUD телеметрії |
| `Ctrl+A` / `C` / `X` / `V` | Виділити / копіювати / вирізати / вставити в полях вводу |

*(Працюють і на англійській, і на українській розкладці клавіатури.)*

## FAQ

<details>
<summary><strong>Чому Windows SmartScreen показує попередження?</strong></summary>
<p>CineCast збирається через GitHub Actions без платного комерційного EV-сертифіката. Натисни <strong>«Детальніше» → «Виконати в будь-якому разі»</strong>. Весь вихідний код і логи збірок відкриті в цьому репозиторії.</p>
</details>

<details>
<summary><strong>Як підключаються друзі?</strong></summary>
<p>В одній мережі Wi-Fi/LAN — через локальне посилання з верхньої панелі (якщо блокує фаєрвол, дозволь TCP-порт <code>38420</code>). Через інтернет — увімкни вбудований Cloudflare Quick Tunnel і отримай тимчасове посилання <code>https://*.trycloudflare.com/?key=...</code>.</p>
</details>

<details>
<summary><strong>Чи зміна субтитрів або аудіо впливає на інших?</strong></summary>
<p>Ні. Аудіодоріжка, субтитри, розмір шрифту, зсув, гучність, mute, повний екран, HUD та мова — на 100% локальні для кожного глядача.</p>
</details>

<details>
<summary><strong>Немає звуку під час трансляції екрана?</strong></summary>
<p>Перевір, що у вікні вибору екрана увімкнено <em>«Поділитися системним звуком»</em>. Власне прев'ю у хоста вимкнене навмисно проти луни.</p>
</details>

<details>
<summary><strong>Що таке <code>crates/cinecast-desktop</code>?</strong></summary>
<p>Це основний нативний Rust-застосунок на <strong>GPUI 0.3 (DirectX 11)</strong> із вбудованим <strong><code>libmpv-2.dll</code></strong>, що рендерить відео прямо в GPU-текстури (<code>~61 МБ RAM</code>, без дочірніх вікон і чорних екранів). Усередину бінарника вшито React веб-інтерфейс (<code>rust-embed</code>), обхід DNS <code>1.1.1.1</code> DoH для Cloudflare-тунелів, живу <code>MPEG-TS</code> трансляцію екрана (<code>ddagrab</code>/<code>gdigrab</code>) для десктопу й браузера (<code>mpegts.js</code>) та автооновлення з GitHub Releases у 1 клік.</p>
</details>

## Чого CineCast не робитиме

- **Вимагати акаунтів, логінів або підписок.**
- **Заливати твої фільми у сторонні хмари.**
- **Містити рекламу, трекери чи телеметрію.**
- **Замінювати Discord.** Голосовий чат залишається в Discord — CineCast робить тільки відео.
- **Миготіти чорними вікнами консолі** при запуску `ffmpeg`, `ffprobe` чи `cloudflared` (усі процеси стартують із `CREATE_NO_WINDOW`).

## Зворотний зв'язок

Знайшов баг або є ідея? Відкрий issue на [GitHub Issues](https://github.com/Inqvizi/cinecast/issues). Вкажи версію CineCast, версію Windows і режим («Кіно» чи «Екран»).

## Збірка з вихідного коду

Вимоги: **Windows 10/11**, Visual Studio Build Tools (MSVC), **Rust** (`rustup` із `clippy` і `rustfmt`), **Node.js 20+**, **FFmpeg & FFprobe**, опціонально **cloudflared**.

```bash
git clone https://github.com/Inqvizi/cinecast.git
cd cinecast
npm install
npm run build   # збирає dist/, який вшивається у cinecast-server через rust-embed

# Збірка нативного GPUI десктоп-застосунку
cargo build --release --manifest-path crates/cinecast-desktop/Cargo.toml
# Поклади libmpv-2.dll поруч із crates/cinecast-desktop/target/release/cinecast-desktop.exe
```

### Збірка Windows-інсталятора (`NSIS`)

```powershell
makensis installer/cinecast.nsi   # створює release/CineCast-Setup.exe
```

### Перевірки (CI-гейти)

```bash
npm run check:i18n   # паритет ключів en.json ↔ uk.json
npm run typecheck    # tsc --noEmit
npm run build        # прод-збірка Vite

cargo fmt --manifest-path crates/cinecast-server/Cargo.toml --check
cargo clippy --manifest-path crates/cinecast-server/Cargo.toml -- -D warnings
cargo test --manifest-path crates/cinecast-server/Cargo.toml

cargo clippy --manifest-path crates/cinecast-desktop/Cargo.toml -- -D warnings
cargo test --manifest-path crates/cinecast-desktop/Cargo.toml
```

Дивись [AGENTS.md](./AGENTS.md) — архітектура, дизайн-токени, правила i18n та Git-воркфлоу.

## Приватність

CineCast не збирає, не зберігає і не відправляє жодної телеметрії чи персональних даних. Мережа використовується лише для:

1. Роздачі кімнати в LAN (або через Cloudflare Quick Tunnel, лише коли ти його вмикаєш).
2. P2P-з'єднань WebRTC під час браузерного стріму екрана.
3. Резолву `*.trycloudflare.com` через Cloudflare DoH (`1.1.1.1`), якщо системний DNS провайдера не справляється.
4. Перевірки оновлень на GitHub Releases (`/releases/latest`).

## Подяки

Створено за допомогою [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), [libmpv](https://mpv.io/), [Axum](https://github.com/tokio-rs/axum), [Tokio](https://tokio.rs/), [FFmpeg](https://ffmpeg.org/), [hls.js](https://github.com/video-dev/hls.js/), [React](https://react.dev/), [Tailwind CSS v4](https://tailwindcss.com/), [Lucide](https://lucide.dev/), [rust-embed](https://github.com/pyrossh/rust-embed), [NSIS](https://nsis.sourceforge.io/) та [cloudflared](https://github.com/cloudflare/cloudflared).

## Назва

**CineCast** — *Cine* для якісних домашніх кіновечорів, *Cast* для миттєвого стріму екрана у 60 fps прямо з твого ПК.

## Ліцензія

Поширюється під ліцензією **[MIT License](./LICENSE)**.

Copyright © 2026 Oleksandr Firko (Inqvizi).
