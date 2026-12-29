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
    Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const APP_NAME: &str = "RusTube Music Desktop App";
pub const MAIN_LABEL: &str = "main";
pub const SETTINGS_LABEL: &str = "settings";
pub const MINIPLAYER_LABEL: &str = "miniplayer";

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
    let js = inject::execute_js(command, data)?;
    match app.get_webview_window(MAIN_LABEL) {
        Some(window) => window.eval(&js).map_err(|e| e.to_string()),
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
    let sep = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
    let sep2 = PredefinedMenuItem::separator(app).map_err(|e| e.to_string())?;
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
            &settings,
            &sep2,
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

    let state = AppState {
        config: initial_config.clone(),
        config_path: config_path.clone(),
        player: initial_player.clone(),
        player_watch: player_watch.clone(),
        companion_tx: companion_tx.clone(),
        shortcut_commands: Arc::new(RwLock::new(HashMap::new())),
        failed_shortcuts: Arc::new(RwLock::new(HashMap::new())),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_opener::init())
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
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            if let Err(e) = setup_tray(&handle) {
                eprintln!("[tray] не удалось создать трей: {e}");
            }

            let cfg = initial_config.read().unwrap().clone();
            let main_window =
                create_main_window(&handle, &cfg).expect("не удалось создать главное окно");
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
