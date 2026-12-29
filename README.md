# 🎵 RusTube Music Desktop App

![Rust](https://img.shields.io/badge/Rust-Tauri%202-orange) ![License](https://img.shields.io/badge/license-GPL--3.0-blue) ![Electron](https://img.shields.io/badge/Electron-нет%20❌-lightgrey)

Лёгкий десктопный клиент **YouTube Music**, переписанный на **Rust + Tauri 2**
вместо Electron. Главное окно — это `music.youtube.com` в **системном WebView**
(WebKitGTK на Linux, WebView2 на Windows, WKWebView на macOS), вокруг которого
живёт небольшой Rust-код: окно, трей, горячие клавиши, companion-server,
уведомления и интеграции.

> ⚠️ **Неофициальный проект.** Не аффилирован с YouTube, Google и RuTube.
> Название — как попросил автор этой переписи; внутри приложение честно
> открывает именно YouTube Music. Если найдёте ошибки — открывайте issue.

Основано на идеях и структуре конфига/API проекта
[ytmdesktop](https://github.com/ytmdesktop/ytmdesktop) (GPL-3.0). Исходники
оригинала на Electron/Vue/TypeScript здесь не используются — вся логика
переписана заново на Rust + голый HTML/JS без сборщиков.

---

## 1. Почему это должно есть меньше RAM

Честно: экономит не «Rust сам по себе», а архитектура.

| | Electron (оригинал) | RusTube на Tauri |
|---|---|---|
| Движок страницы | Встроенный Chromium (~целый браузер) | Системный WebView (WebKitGTK / WebView2 / WKWebView) |
| Рантайм приложения | Node.js + Chromium (main + renderer + GPU-процесс) | Один Rust-бинарник, дерево нативных библиотек ОС |
| Фронтенд своих окон | Vue 3 + Vite + зависимости | Голый HTML/CSS/JS, сборка не нужна |
| Companion-server | Fastify + socket.io | axum на tokio, только когда включён |
| Бинарник | 150–250 МБ с Chromium | Цель — единицы МБ (зависит от платформы) |
| RAM в простое* | ~300–500 МБ | Ожидается ~80–150 МБ |

\* Это **порядки величин и ожидания**, а не замер с этого репозитория:
большую часть RAM в любом случае съедает сама страница YouTube Music внутри
WebView. Точный расход зависит от ОС и движка. Замерьте на своей машине
(Диспетчер задач / `top`, либо `/usr/bin/time -v ./app`) и делитесь цифрами в
issues — тогда таблицу можно будет заменить реальными измерениями.

Что ещё помогает:

- по умолчанию **ничего лишнего не крутится в фоне**: companion-server,
  Discord Presence и Last.fm запускаются только если вы их включили;
- релизный профиль Rust: `strip`, `panic = "abort"`, тонкий LTO, один
  codegen-unit (см. `[profile.release]` в `src-tauri/Cargo.toml`);
- состояние плеера инжект-скрипт шлёт ~раз в секунду и по событиям плеера,
  а не гоняет весь Redux-стор, как это делал оригинал.

## 2. Что умеет (v0.1.0)

- [x] Главное окно с YouTube Music, сохранение сессии/логина
      (данные WebView лежат в каталоге приложения), «продолжить с последнего
      места», внешние ссылки открываются в системном браузере
- [x] Стрелки «назад/вперёд» внутри страницы, скрытие кнопки Cast — на уровне
      инжект-скрипта, как в оригинале
- [x] Тре́й: показать окно, play/pause, next/prev, мини-плеер, настройки, выход;
      сворачивание в трей при закрытии (опция)
- [x] Мини-плеер: обложка, название, прогресс, основные кнопки управления
- [x] Окно настроек на чистом HTML/JS: общие опции, zoom, custom CSS,
      глобальные горячие клавиши, companion-токены, Discord Client ID,
      Last.fm ключи
- [x] Глобальные горячие клавиши (формат акселераторов оригинала,
      например `CommandOrControl+Shift+P`, `MediaPlayPause`)
- [x] Уведомления о смене трека (опция)
- [x] Автозапуск при входе в систему, единственный экземпляр приложения
- [x] Состояние плеера → события Tauri для своих окон, прошлый формат API v1
      для companion-server (числовые enum-коды, `video`/`player`/`playlistId`)
- [x] **Companion-server** на порту **9863** (как оригинал): `axum` вместо
      Fastify; `GET /api/v1/state`, `POST /api/v1/command`, WebSocket-realtime
- [x] **Discord Rich Presence** — минимальный клиент локального IPC
      (Linux/macOS; на Windows — пока заглушка с предупреждением в логе)
- [x] **Last.fm scrobble** — подпись запросов, скроббл при достижении
      заданного процента трека (нужны свои ключи и готовая сессия)
- [x] Custom CSS из файла, масштаб интерфейса (zoom)

### Чего пока нет (roadmap)

- [ ] Очередь треков (`queue`) в состоянии плеера — публичный player API её
      не отдаёт, нужен вариант через внутренний стор как в оригинале
- [ ] Команды очереди `queueAdd/queueRemove/queueMove`, `playQueueIndex`
      по-настоящему (сейчас best-effort/ошибка)
- [ ] socket.io-совместимый realtime (сейчас обычный WebSocket) и флоу
      авторизации companion-клиентов код→токен через окно
- [ ] mDNS-объявление `_ytmdesktop._tcp` в локальной сети
- [ ] Кастомный titlebar в стиле оригинала (сейчас нативные декорации окна)
- [ ] Discord IPC на Windows (именованные каналы)
- [ ] Полный флоу авторизации Last.fm в UI (токен→сессия есть функцией в коде)
- [ ] Автообновление приложения (Tauri updater требует подписи релизов)
- [ ] `progressInTaskbar`, `ratioVolume`, `enableSpeakerFill`,
      `disableHardwareAcceleration` из схемы оригинала — поля конфига есть,
      но на Tauri/WebView пока не применяются

## 3. Сборка

### Что нужно

- **Rust** актуальный stable (проект заявлен под rustc ≥ 1.90 — свежие
  версии Tauri иначе не соберутся): <https://rustup.rs>
- **Tauri CLI**: `cargo install tauri-cli --version "^2" --locked`
  (или `npm i -g @tauri-apps/cli`)
- Платформенные зависимости Tauri:
  - **Windows**: WebView2 обычно уже есть в Windows 11; для сборки нужен
    MSVC Build Tools.
  - **Linux** (Debian/Ubuntu):
    ```bash
    sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev \
      libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev \
      pkg-config libssl-dev
    ```
  - **macOS**: Xcode Command Line Tools (`xcode-select --install`).

### Команды

```bash
git clone <ваш-репозиторий> rustube-music-desktop-app
cd rustube-music-desktop-app

cargo tauri dev      # разработка и запуск
cargo tauri build    # релизные установщики в src-tauri/target/release/bundle/
```

Фронтенд своих окон — статика без сборщика (`ui/`), Node.js для сборки
**не нужен**.

### Релизы через GitHub Actions

В репозитории уже лежат workflow:

- `.github/workflows/ci.yml` — fmt/clippy/test на каждый push/PR (Linux);
- `.github/workflows/release.yml` — по тегу `v*` собирает Windows/Linux/macOS
  через `tauri-apps/tauri-action` и публикует черновик релиза на GitHub:

```bash
git tag v0.1.0 && git push origin v0.1.0
```

Сборки не подписаны (нет сертификатов/подписей обновлений) — при первом
запуске система может показать предупреждение; это нормально для v0.1.

## 4. Конфигурация

Один файл `config.json`:

| ОС | Путь |
|---|---|
| Linux | `~/.config/com.rustube.musicdesktop/config.json` |
| Windows | `%APPDATA%\com.rustube.musicdesktop\config.json` |
| macOS | `~/Library/Application Support/com.rustube.musicdesktop/config.json` |

Структура полей повторяет схему оригинала (`general`, `appearance`,
`playback`, `integrations`, `shortcuts`, `state`, `lastfm`, `developer`,
в camelCase), значения по умолчанию — те же, что в ytmdesktop 2.1
(zoom 100%, Last.fm 50%, companion выключен и т.д.). Конфиг от Electron-версии
при желании можно скопировать вручную (пути файлов отличаются).

Горячие клавиши пишутся в формате Electron (`CommandOrControl+...`,
`MediaPlayPause`) и при регистрации конвертируются в формат Tauri — так
конфиги остаются совместимыми.

## 5. Companion API

Сервер слушает `0.0.0.0:9863` и включается в настройках.

```http
GET  /api/v1/state          -> {"player": {...}, "video": {...}|null, "playlistId": ...}
POST /api/v1/command        -> {"command": "next"} | {"command": "setVolume", "data": 50}
GET  /health                -> ok
WS   /api/v1/realtime?token=... -> текстовые фреймы с тем же JSON, что /state
```

Команды: `playPause, play, pause, volumeUp, volumeDown, setVolume, mute,
unmute, toggleMute, seekTo, next, previous, repeatMode/cycleRepeatMode,
shuffle, toggleLike, toggleDislike, changeVideo/navigate, playQueueIndex*`
(* — см. roadmap).

Ответ `/state` совместим с `transformPlayerState` оригинала, включая
числовые коды (`trackState`: 1 = playing, `likeStatus`: 2 = like и т.д.).

**Авторизация:** если в настройках задан список токенов, нужен заголовок
`Authorization: Bearer <token>` (для WebSocket токен можно передать в
`?token=`). Если токенов нет — сервер открыт всем в локальной сети:
не пробрасывайте порт 9863 наружу без токенов.

**Главное отличие от оригинала:** realtime — обычный WebSocket, а не
socket.io. Браузерные расширения и клиенты, завязанные на socket.io,
потребуют небольшой адаптации протокола.

## 6. Безопасность и инжект-скрипт

Это важно знать про архитектуру:

- Главному окну разрешён доступ к Tauri IPC с удалённого origin
  `music.youtube.com` (`capabilities/remote.json`), иначе инжект-скрипт
  не сможет сообщить Rust состояние плеера. Это осознанный компромисс
  всех обёрток такого типа.
- Компенсация на уровне Rust: команду `report_player_state` принимает
  **только** главное окно, а команды управления `player_execute`
  **запрещены** именно главному (удалённому) окну — их могут вызывать
  только локальные окна приложения. То есть страница не может дёргать
  произвольные команды управления вашим плеером сверх того, что уже
  делает сама страница YTM.
- Инжект-скрипт (`src-tauri/src/inject.rs`) работает только на
  `music.youtube.com`, обёрнут в try/catch и при ошибках ничего не
  ломает в самой странице.
- Навигация главного окна ограничена доменами YouTube/Google (нужны для
  логина); всё остальное открывается в системном браузере.
- Токены companion-server и ключи Last.fm хранятся в локальном
  `config.json` в открытом виде (файл доступен только вашей учёной записи).
  В оригинале токены шифровались через Electron `safeStorage` — учтите
  разницу.

## 7. Структура проекта

```
rustube-music-desktop-app/
├── README.md
├── LICENSE                     # GPL-3.0-only, как у оригинала
├── scripts/make_icons.py       # генерация иконок (Pillow)
├── ui/                         # свои окна без сборщика
│   ├── settings.html           # окно настроек
│   ├── miniplayer.html         # мини-плеер
│   └── assets/                 # style.css, settings.js, miniplayer.js
└── src-tauri/
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── capabilities/           # default (локальные окна) + remote-main
    ├── icons/                  # png/ico/icns
    └── src/
        ├── main.rs
        ├── lib.rs              # окна, трей, плагины, общие хелперы
        ├── commands.rs         # Tauri-команды
        ├── config.rs           # конфиг (схема оригинала, serde)
        ├── player_state.rs     # типы плеера + формат API v1
        ├── inject.rs           # JS-хук страницы + генератор команд
        ├── shortcuts.rs        # горячие клавиши (Electron -> Tauri)
        ├── companion.rs        # axum companion-server :9863
        └── integrations.rs     # Discord IPC + Last.fm scrobble
```

## 8. Лицензия и благодарности

GPL-3.0-only (см. `LICENSE`) — та же лицензия, что у исходного
[ytmdesktop](https://github.com/ytmdesktop/ytmdesktop). Спасибо его
авторам и контрибьюторам за идеи, за схему конфига и за companion API,
который здесь сохранён максимально совместимым.

YouTube, YouTube Music и логотипы — товарные знаки Google LLC.
Проект неофициальный и создан в некоммерческих целях.
