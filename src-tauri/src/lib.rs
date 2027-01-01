//! RusTube Music Desktop App — перепись Electron-приложения ytmdesktop
//! на Rust + Tauri 2.
//!
//! Идея проста: главное окно — это по сути `music.youtube.com` в системном
//! WebView (WebKitGTK / WebView2 / WKWebView), а не встроенный Chromium
//! из Electron. Rust-код отвечает за окно, трей, хоткеи, конфиг,
//! companion-server и интеграции, а в страницу встраивается небольшой
//! JS-хук (см. [`inject`]).

pub mod commands;
pub mod companion;
pub mod config;
pub mod inject;
pub mod integrations;
pub mod library;
pub mod offline;
pub mod player_state;
pub mod shortcuts;

use config::AppConfig;
use player_state::PlayerState;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const APP_NAME: &str = "RusTube Music Desktop App";
pub const MAIN_LABEL: &str = "main";
pub const SETTINGS_LABEL: &str = "settings";
pub const MINIPLAYER_LABEL: &str = "miniplayer";

/// Какой режим сейчас открыт в главном окне.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    /// music.youtube.com в WebView (нужен интернет).
    Online,
    /// Встроенная офлайн-библиотека (`ui/offline.html`), интернет не нужен.
    Offline,
}

/// Общее состояние приложения, доступное всем командам и воркерам.
pub struct AppState {
    pub config: Arc<RwLock<AppConfig>>,
    pub config_path: PathBuf,
    pub player: Arc<RwLock<PlayerState>>,
    /// watch-канал для воркеров интеграций (Discord/Last.fm).
    pub player_watch: tokio::sync::watch::Sender<PlayerState>,
    /// broadcast-канал для companion WebSocket-клиентов.
    pub companion_tx: tokio::sync::broadcast::Sender<PlayerState>,
    /// Активные хоткеи: строка Tauri-акселератора → команда плеера.
    pub shortcut_commands: Arc<RwLock<HashMap<String, String>>>,
    /// Результат последней регистрации каждого хоткея (для UI настроек).
    pub failed_shortcuts: Arc<RwLock<HashMap<String, bool>>>,
    /// Текущий режим главного окна (онлайн/офлайн).
    pub mode: Arc<RwLock<AppMode>>,
    /// Доступен ли YouTube Music (обновляет фоновый монитор соединения).
    pub online: Arc<RwLock<bool>>,
    /// Каталог офлайн-библиотеки.
    pub library_dir: PathBuf,
    /// Индекс офлайн-библиотеки (список треков).
    pub library: Arc<RwLock<library::LibraryIndex>>,
    /// Порт локального медиа-сервера, отдающего файлы библиотеки.
    pub media_port: Arc<RwLock<Option<u16>>>,
}

fn is_allowed_navigation(url: &url::Url) -> bool {
    let host = url.host_str().unwrap_or("");
    host == "music.youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube.com"
        || host == "accounts.google.com"
        || host == "google.com"
        || host.ends_with(".google.com")
        || host.ends_with(".googleusercontent.com")
}

pub fn create_main_window(
    app: &tauri::AppHandle,
    cfg: &AppConfig,
) -> Result<WebviewWindow, String> {
    if let Some(existing) = app.get_webview_window(MAIN_LABEL) {
        return Ok(existing);
    }
    let start_url: url::Url = cfg
        .start_url()
        .parse()
        .unwrap_or_else(|_| "https://music.youtube.com/".parse().unwrap());
    let app_handle = app.clone();

    let mut builder = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::External(start_url))
        .title(APP_NAME)
        .inner_size(1280.0, 800.0)
        .min_inner_size(860.0, 560.0)
        .center();
    if let Some(b) = &cfg.state.window_bounds {
        builder = builder
            .position(b.x as f64, b.y as f64)
            .inner_size(b.width as f64, b.height as f64);
    }
    if cfg.state.window_maximized {
        builder = builder.maximized(true);
    }
    let window = builder
        // Доступ к __TAURI__ нужен инжект-скрипту на удалённой странице.
        // Подробнее и про риски — README §6 «Безопасность».
        .initialization_script(inject::HOOK_JS)
        .on_navigation(move |url| {
            // Запоминаем последний адрес на music.youtube.com для «продолжить с места».
            if url.host_str() == Some("music.youtube.com") {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    let url_string = url.to_string();
                    let clone = {
                        let mut cfg = state.config.write().unwrap();
                        if cfg.state.last_url != url_string {
                            cfg.state.last_url = url_string;
                            Some(cfg.clone())
                        } else {
                            None
                        }
                    };
                    if let Some(cfg) = clone {
                        let _ = crate::config::save_config(&state.config_path, &cfg);
                    }
                }
            }
            if is_allowed_navigation(url) {
                true
            } else {
                // Внешние ссылки (магазины, соцсети и т.п.) — в системный браузер.
                use tauri_plugin_opener::OpenerExt;
                let _ = app_handle.opener().open_url(url.to_string(), None::<&str>);
                false
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(window)
}

pub fn show_settings_window(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, SETTINGS_LABEL, WebviewUrl::App("settings.html".into()))
        .title(format!("{APP_NAME} — настройки"))
        .inner_size(760.0, 640.0)
        .min_inner_size(560.0, 440.0)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn toggle_miniplayer_window(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(MINIPLAYER_LABEL) {
        let visible = window.is_visible().unwrap_or(false);
        if visible {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
        return Ok(());
    }
    WebviewWindowBuilder::new(
        app,
        MINIPLAYER_LABEL,
        WebviewUrl::App("miniplayer.html".into()),
    )
    .title("RusTube Music — мини-плеер")
    .inner_size(380.0, 148.0)
    .min_inner_size(300.0, 120.0)
    .decorations(false)
    .always_on_top(true)
    .build()
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    // Окна ещё нет (например, приложение запустили свёрнутым в трей):
    // открываем то, что подходит по текущему состоянию сети.
    let (online, cfg) = match app.try_state::<AppState>() {
        Some(state) => {
            let online = *state.online.read().unwrap();
            let cfg = state.config.read().unwrap().clone();
            (online, cfg)
        }
        None => (true, AppConfig::default()),
    };
    let created = if online {
        create_main_window(app, &cfg).map(|_| AppMode::Online)
    } else {
        offline::create_offline_window(app, &cfg).map(|_| AppMode::Offline)
    };
    match created {
        Ok(mode) => {
            if let Some(state) = app.try_state::<AppState>() {
                *state.mode.write().unwrap() = mode;
            }
            if let Some(window) = app.get_webview_window(MAIN_LABEL) {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
        Err(e) => eprintln!("[window] не удалось создать главное окно: {e}"),
    }
}

/// Применяет zoom и custom CSS к главному окну (если файл CSS читается).
pub fn apply_appearance(app: &tauri::AppHandle, cfg: &AppConfig) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let css = if cfg.appearance.custom_css_enabled {
            cfg.appearance
                .custom_css_path
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p).ok())
        } else {
            None
        };
        let js = inject::appearance_js(cfg.appearance.zoom, css.as_deref());
        let _ = window.eval(&js);
    }
}

pub fn apply_autostart(app: &tauri::AppHandle, enable: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let result = if enable {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    if let Err(e) = result {
        eprintln!("[autostart] не удалось обновить автозапуск: {e}");
    }
}

/// Выполняет команду управления в главном окне — общий путь для
/// хоткеев, трея и companion-server.
pub fn execute_on_main(
    app: &tauri::AppHandle,
    command: &str,
    data: Option<serde_json::Value>,
) -> Result<(), String> {
    let mode = app
        .try_state::<AppState>()
        .map(|s| *s.mode.read().unwrap())
        .unwrap_or(AppMode::Online);
    match app.get_webview_window(MAIN_LABEL) {
        Some(window) => {
            // Офлайн-окно — локальная страница (offline.html) со своим плеером,
            // онлайн-окно — удалённая страница YouTube Music.
            let url = window.url().ok();
            let local_window = url
                .as_ref()
                .map(|u| u.scheme() != "https")
                .unwrap_or(false);
            let offline_mode = mode == AppMode::Offline || local_window;
            let js = if offline_mode {
                inject::execute_offline_js(command, data)?
            } else {
                inject::execute_js(command, data)?
            };
            window.eval(&js).map_err(|e| e.to_string())
        }
        None => Err("главное окно не создано".into()),
    }
}

fn setup_tray(app: &tauri::AppHandle) -> Result<(), String> {
    let show = MenuItem::with_id(app, "show", "Показать окно", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let play_pause = MenuItem::with_id(app, "play_pause", "Играть / Пауза", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let next = MenuItem::with_id(app, "next", "Следующий трек", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let prev = MenuItem::with_id(app, "prev", "Предыдущий трек", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let mini = MenuItem::with_id(app, "miniplayer", "Мини-плеер", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let settings = MenuItem::with_id(app, "settings", "Настройки", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let download = MenuItem::with_id(
        app,
        "download",
        "Скачать текущий трек в офлайн-библиотеку",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let offline_item = MenuItem::with_id(
        app,
        "offline",
        "Офлайн-библиотека (без интернета)",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let online_item = MenuItem::with_id(
        app,
        "online",
        "YouTube Music (онлайн)",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let sep2 = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let sep3 = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let quit =
        MenuItem::with_id(app, "quit", "Выйти", true, None::<&str>).map_err(|e| e.to_string())?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &play_pause,
            &next,
            &prev,
            &sep,
            &mini,
            &download,
            &offline_item,
            &online_item,
            &sep2,
            &settings,
            &sep3,
            &quit,
        ],
    )
    .map_err(|e| e.to_string())?;

    let mut builder = TrayIconBuilder::new()
        .tooltip(APP_NAME)
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "play_pause" => {
                let _ = execute_on_main(app, "playPause", None);
            }
            "next" => {
                let _ = execute_on_main(app, "next", None);
            }
            "prev" => {
                let _ = execute_on_main(app, "previous", None);
            }
            "miniplayer" => {
                let _ = toggle_miniplayer_window(app);
            }
            "settings" => {
                let _ = show_settings_window(app);
            }
            "download" => {
                commands::spawn_download_current(app);
            }
            "offline" => {
                let _ = offline::switch_to_offline(app);
            }
            "online" => {
                // Если YouTube Music недоступен — остаёмся в офлайне.
                let online = offline::probe_online(std::time::Duration::from_secs(2));
                if let Some(state) = app.try_state::<AppState>() {
                    *state.online.write().unwrap() = online;
                }
                let _ = app.emit(
                    "connectivity-changed",
                    serde_json::json!({ "online": online }),
                );
                if online {
                    let _ = offline::switch_to_online(app);
                } else {
                    let _ = offline::switch_to_offline(app);
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config_path = config::default_config_path();
    let loaded_config = config::load_config(&config_path);
    // Не падаем, если записать конфиг сейчас нельзя (первый запуск в read-only месте).
    let _ = config::save_config(&config_path, &loaded_config);

    let (player_watch, _player_rx_seed) = tokio::sync::watch::channel(PlayerState::default());
    let (companion_tx, _) = tokio::sync::broadcast::channel::<PlayerState>(64);

    let initial_config = Arc::new(RwLock::new(loaded_config));
    let initial_player = Arc::new(RwLock::new(PlayerState::default()));

    // Офлайн-библиотека: каталог, индекс треков и локальный медиа-сервер.
    let library_dir = library::library_dir(&initial_config.read().unwrap());
    let _ = library::ensure_dirs(&library_dir);
    let library_index = Arc::new(RwLock::new(library::load_index(&library_dir)));
    let media_port = Arc::new(RwLock::new(library::start_media_server(
        library_dir.clone(),
        library_index.clone(),
    )));

    let state = AppState {
        config: initial_config.clone(),
        config_path: config_path.clone(),
        player: initial_player.clone(),
        player_watch: player_watch.clone(),
        companion_tx: companion_tx.clone(),
        shortcut_commands: Arc::new(RwLock::new(HashMap::new())),
        failed_shortcuts: Arc::new(RwLock::new(HashMap::new())),
        mode: Arc::new(RwLock::new(AppMode::Online)),
        online: Arc::new(RwLock::new(true)),
        library_dir,
        library: library_index,
        media_port,
    };

    let initial_online = state.online.clone();
    let initial_mode = state.mode.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::ShortcutState;
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let command = app.try_state::<AppState>().and_then(|s| {
                        s.shortcut_commands
                            .read()
                            .ok()
                            .and_then(|m| m.get(&shortcut.to_string()).cloned())
                    });
                    if let Some(cmd) = command {
                        let _ = execute_on_main(app, &cmd, None);
                    }
                })
                .build(),
        )
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::save_config,
            commands::reset_config,
            commands::get_failed_shortcuts,
            commands::report_player_state,
            commands::player_execute,
            commands::get_player_state,
            commands::open_settings,
            commands::show_main_window,
            commands::toggle_miniplayer,
            commands::get_library,
            commands::refresh_library,
            commands::import_audio_files,
            commands::open_library_folder,
            commands::delete_track,
            commands::get_media_base,
            commands::get_online_status,
            commands::open_online,
            commands::open_offline,
            commands::download_current_track,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            if let Err(e) = setup_tray(&handle) {
                eprintln!("[tray] не удалось создать трей: {e}");
            }

            let cfg = initial_config.read().unwrap().clone();

            // Главное новшество v1.0.0: если YouTube Music недоступен,
            // открываем офлайн-библиотеку, а не страницу с ошибкой.
            let online = offline::probe_online(std::time::Duration::from_secs(3));
            *initial_online.write().unwrap() = online;
            let start_offline = !online && cfg.offline.auto_open_offline;
            let main_window = if start_offline {
                offline::create_offline_window(&handle, &cfg)
                    .expect("не удалось создать окно офлайн-библиотеки")
            } else {
                create_main_window(&handle, &cfg).expect("не удалось создать главное окно")
            };
            *initial_mode.write().unwrap() = if start_offline {
                AppMode::Offline
            } else {
                AppMode::Online
            };
            eprintln!(
                "[offline] YouTube Music {} — открыт {} режим",
                if online { "доступен" } else { "недоступен" },
                if start_offline { "офлайн" } else { "онлайн" }
            );
            if cfg.general.start_minimized {
                let _ = main_window.hide();
            }
            let css_content: Option<String> = if cfg.appearance.custom_css_enabled {
                cfg.appearance
                    .custom_css_path
                    .as_deref()
                    .and_then(|path| std::fs::read_to_string(path).ok())
            } else {
                None
            };
            let appearance = inject::appearance_js(cfg.appearance.zoom, css_content.as_deref());
            let _ = main_window.eval(&appearance);

            // Хоткеи.
            shortcuts::register_all(&handle, &initial_config.read().unwrap());

            // Автозапуск синхронизируем с конфигом при старте.
            apply_autostart(&handle, cfg.general.start_on_boot);

            // Интеграции и companion-server работают только если включены:
            // ничего лишнего в фоне по умолчанию не крутится (это и есть экономия RAM).
            if cfg.integrations.discord_presence_enabled {
                integrations::spawn_discord_worker(
                    initial_config.clone(),
                    player_watch.subscribe(),
                );
            }
            if cfg.integrations.last_fm_enabled {
                integrations::spawn_lastfm_worker(initial_config.clone(), player_watch.subscribe());
            }
            if cfg.integrations.companion_server_enabled {
                companion::spawn(companion::CompanionState {
                    app: handle.clone(),
                    config: initial_config.clone(),
                    player: initial_player.clone(),
                    tx: companion_tx.clone(),
                });
            }

            // Фоновый монитор соединения: шлёт connectivity-changed,
            // чтобы офлайн-окно знало, когда YouTube Music снова доступен.
            offline::spawn_watcher(handle.clone());

            Ok(())
        })
        .on_window_event(|window, event| {
            // Геометрию главного окна держим в конфиге в памяти на каждое движение,
            // а на диск пишем при закрытии (см. CloseRequested ниже).
            if window.label() == MAIN_LABEL {
                match event {
                    tauri::WindowEvent::Moved(pos) => {
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            if let Ok(mut cfg) = state.config.write() {
                                let b = cfg.state.window_bounds.get_or_insert(
                                    crate::config::WindowBounds {
                                        x: pos.x,
                                        y: pos.y,
                                        width: 1280,
                                        height: 800,
                                    },
                                );
                                b.x = pos.x;
                                b.y = pos.y;
                            }
                        }
                    }
                    tauri::WindowEvent::Resized(size) => {
                        if let Some(state) = window.app_handle().try_state::<AppState>() {
                            if let Ok(mut cfg) = state.config.write() {
                                let b = cfg.state.window_bounds.get_or_insert(
                                    crate::config::WindowBounds {
                                        x: 0,
                                        y: 0,
                                        width: size.width,
                                        height: size.height,
                                    },
                                );
                                b.width = size.width;
                                b.height = size.height;
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == MAIN_LABEL {
                    if let Some(state) = window.app_handle().try_state::<AppState>() {
                        let pos = window.outer_position().ok();
                        let size = window.inner_size().ok();
                        let maximized = window.is_maximized().unwrap_or(false);
                        let mut cfg = state.config.write().unwrap();
                        if let (Some(pos), Some(size)) = (pos, size) {
                            cfg.state.window_bounds = Some(crate::config::WindowBounds {
                                x: pos.x,
                                y: pos.y,
                                width: size.width,
                                height: size.height,
                            });
                        }
                        cfg.state.window_maximized = maximized;
                        let clone = cfg.clone();
                        drop(cfg);
                        let _ = crate::config::save_config(&state.config_path, &clone);
                    }
                }
                if window.label() == MAIN_LABEL {
                    let hide_to_tray = window
                        .app_handle()
                        .try_state::<AppState>()
                        .map(|s| {
                            s.config
                                .read()
                                .map(|c| c.general.hide_to_tray_on_close)
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    if hide_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("ошибка запуска приложения RusTube Music Desktop App")
        .run(|_app_handle, _event| {});
}
