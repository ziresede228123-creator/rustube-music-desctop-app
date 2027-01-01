//! Офлайн-режим: проверка доступности YouTube Music, переключение окон
//! «онлайн ↔ офлайн» и фоновый монитор соединения.
//!
//! Логика простая:
//! - при старте приложение проверяет, отвечает ли `music.youtube.com`;
//!   если нет — вместо страницы YouTube Music открывается встроенная
//!   офлайн-библиотека (`ui/offline.html`), которая играет скачанные треки;
//! - пока открыто офлайн-окно, фоновый воркер раз в 20 секунд проверяет
//!   соединение и шлёт событие `connectivity-changed`; когда сеть
//!   появляется, в окне можно нажать «Открыть YouTube Music»;
//! - переключение доступно и из трея в обе стороны.

use crate::config::AppConfig;
use crate::{AppMode, AppState, APP_NAME, MAIN_LABEL};
use std::time::Duration;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const PROBE_URL: &str = "https://music.youtube.com/";

/// Переменные окружения для тестов/отладки: `RUSTUBE_FORCE_OFFLINE=1`
/// принудительно открывает офлайн-режим, `RUSTUBE_FORCE_ONLINE=1` — онлайн.
fn forced_mode() -> Option<bool> {
    let env_true = |k: &str| {
        std::env::var(k)
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    };
    if env_true("RUSTUBE_FORCE_OFFLINE") {
        return Some(false);
    }
    if env_true("RUSTUBE_FORCE_ONLINE") {
        return Some(true);
    }
    None
}

/// Синхронная проверка: доступен ли YouTube Music (любой ответ < 5xx = онлайн).
pub fn probe_online(timeout: Duration) -> bool {
    if let Some(v) = forced_mode() {
        return v;
    }
    let client = match reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(concat!("RusTubeMusic/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(PROBE_URL).send() {
        Ok(resp) => resp.status().as_u16() < 500,
        Err(_) => false,
    }
}

/// Создаёт окно офлайн-библиотеки (тот же label `main`, локальный `offline.html`).
pub fn create_offline_window(
    app: &tauri::AppHandle,
    cfg: &AppConfig,
) -> Result<WebviewWindow, String> {
    if let Some(existing) = app.get_webview_window(MAIN_LABEL) {
        return Ok(existing);
    }
    let mut builder = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("offline.html".into()))
        .title(format!("{APP_NAME} — офлайн"))
        .inner_size(1100.0, 720.0)
        .min_inner_size(760.0, 520.0)
        .center();
    if let Some(b) = &cfg.state.window_bounds {
        builder = builder
            .position(b.x as f64, b.y as f64)
            .inner_size(b.width as f64, b.height as f64);
    }
    if cfg.state.window_maximized {
        builder = builder.maximized(true);
    }
    builder.build().map_err(|e| e.to_string())
}

/// Переключает главное окно в офлайн-режим. Вызывать с главного потока.
pub fn switch_to_offline(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.destroy();
    }
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    create_offline_window(app, &cfg)?;
    if let Some(state) = app.try_state::<AppState>() {
        *state.mode.write().unwrap() = AppMode::Offline;
    }
    let _ = app.emit("mode-changed", serde_json::json!({ "mode": "offline" }));
    Ok(())
}

/// Переключает главное окно в онлайн-режим (YouTube Music). С главного потока.
pub fn switch_to_online(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(MAIN_LABEL) {
        let _ = w.destroy();
    }
    let cfg = app.state::<AppState>().config.read().unwrap().clone();
    crate::create_main_window(app, &cfg)?;
    if let Some(state) = app.try_state::<AppState>() {
        *state.mode.write().unwrap() = AppMode::Online;
    }
    let _ = app.emit("mode-changed", serde_json::json!({ "mode": "online" }));
    Ok(())
}

/// Переключение режима из фонового потока: окна создаются на главном потоке.
pub fn switch_mode_from_worker(app: &tauri::AppHandle, mode: AppMode) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let app2 = app.clone();
    app.run_on_main_thread(move || {
        let r = match mode {
            AppMode::Online => switch_to_online(&app2),
            AppMode::Offline => switch_to_offline(&app2),
        };
        let _ = tx.send(r);
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(15))
        .map_err(|_| "таймаут переключения окна".to_string())?
}

/// Фоновый монитор соединения: раз в 20 секунд проверяет YouTube Music
/// и рассылает событие `connectivity-changed` (`{online: bool}`).
pub fn spawn_watcher(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .user_agent(concat!("RusTubeMusic/", env!("CARGO_PKG_VERSION")))
            .build()
        {
            Ok(c) => c,
            Err(_) => return,
        };
        loop {
            let online = if let Some(v) = forced_mode() {
                v
            } else {
                match client.get(PROBE_URL).send().await {
                    Ok(r) => r.status().as_u16() < 500,
                    Err(_) => false,
                }
            };
            let changed = app
                .try_state::<AppState>()
                .map(|s| {
                    let mut g = s.online.write().unwrap();
                    let c = *g != online;
                    *g = online;
                    c
                })
                .unwrap_or(false);
            if changed {
                let _ = app.emit("connectivity-changed", serde_json::json!({ "online": online }));
            }
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
    });
}

