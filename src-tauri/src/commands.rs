//! Tauri-команды, доступные локальным окнам (settings/miniplayer)
//! и — только для `report_player_state` — инжект-скрипту из главного окна.

use crate::config::AppConfig;
use crate::player_state::PlayerState;
use tauri::{AppHandle, Emitter, WebviewWindow};

type CmdResult<T> = Result<T, String>;

#[tauri::command]
pub fn get_config(state: tauri::State<'_, crate::AppState>) -> AppConfig {
    state.config.read().unwrap().clone()
}

#[tauri::command]
pub fn get_player_state(state: tauri::State<'_, crate::AppState>) -> PlayerState {
    state.player.read().unwrap().clone()
}

/// Сохраняет конфиг целиком (окно настроек редактирует весь объект),
/// пишет на диск и применяет «горячие» настройки без перезапуска:
/// хоткеи, автозапуск, zoom + custom CSS в главном окне.
/// Для companion-server и интеграций нужен перезапуск (честно указано в UI).
#[tauri::command]
pub fn save_config(
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
    config: AppConfig,
) -> CmdResult<()> {
    {
        let mut guard = state.config.write().unwrap();
        *guard = config.clone();
    }
    crate::config::save_config(&state.config_path, &config)
        .map_err(|e| format!("не удалось записать config.json: {e}"))?;

    crate::shortcuts::register_all(&app, &config);
    crate::apply_autostart(&app, config.general.start_on_boot);
    crate::apply_appearance(&app, &config);
    let _ = app.emit("config-changed", config);
    Ok(())
}

#[tauri::command]
pub fn reset_config(
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> CmdResult<AppConfig> {
    let config = AppConfig::default();
    save_config(app.clone(), state, config.clone())?;
    Ok(config)
}

/// Единственная команда, разрешённая удалённой странице (главное окно):
/// инжект-скрипт шлёт сюда снимок состояния плеера.
#[tauri::command]
pub fn report_player_state(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, crate::AppState>,
    payload: PlayerState,
) -> CmdResult<()> {
    if window.label() != "main" {
        return Err("report_player_state доступен только главному окну".into());
    }

    let old_video_id = {
        let guard = state.player.read().unwrap();
        guard.video_id().map(|s| s.to_string())
    };
    let new_video_id = payload.video_id().map(|s| s.to_string());

    {
        let mut guard = state.player.write().unwrap();
        *guard = payload.clone();
    }
    // watch-канал для воркеров интеграций:
    let _ = state.player_watch.send(payload.clone());

    // Запоминаем, с какого места продолжать при следующем запуске.
    // Пишем на диск только при смене трека, а не каждую секунду.
    if new_video_id.is_some() && old_video_id != new_video_id {
        let saved_url = window
            .url()
            .ok()
            .filter(|u| u.host_str() == Some("music.youtube.com"))
            .map(|u| u.to_string());
        let mut cfg = state.config.write().unwrap();
        cfg.state.last_video_id = new_video_id.clone().unwrap_or_default();
        cfg.state.last_playlist_id = payload.playlist_id.clone().unwrap_or_default();
        if let Some(u) = saved_url {
            cfg.state.last_url = u;
        }
        let cfg_clone = cfg.clone();
        drop(cfg);
        let _ = crate::config::save_config(&state.config_path, &cfg_clone);
    }

    let _ = app.emit("player-state-changed", payload.clone());
    let _ = state.companion_tx.send(payload.clone());

    // Уведомление о смене трека.
    let show_notif = state
        .config
        .read()
        .unwrap()
        .general
        .show_notification_on_song_change;
    if show_notif && old_video_id != new_video_id {
        if let Some(video) = payload
            .video_details
            .as_ref()
            .filter(|v| !v.title.is_empty())
        {
            use tauri_plugin_notification::NotificationExt;
            let _ = app
                .notification()
                .builder()
                .title(video.title.clone())
                .body(video.author.clone())
                .show();
        }
    }
    Ok(())
}

/// Выполнить команду управления плеером. Вызывать можно только из
/// локальных окон (settings/miniplayer/трей), но не со страницы YouTube.
#[tauri::command]
pub fn player_execute(
    app: AppHandle,
    window: WebviewWindow,
    command: String,
    data: Option<serde_json::Value>,
) -> CmdResult<()> {
    if window.label() == "main" {
        return Err("player_execute недоступен удалённой странице".into());
    }
    crate::execute_on_main(&app, &command, data)
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) -> CmdResult<()> {
    crate::show_main_window(&app);
    Ok(())
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> CmdResult<()> {
    crate::show_settings_window(&app)
}

#[tauri::command]
pub fn toggle_miniplayer(app: AppHandle) -> CmdResult<()> {
    crate::toggle_miniplayer_window(&app)
}

/// Информация о недошедших хоткеях для окна настроек
/// (аналог failed-флагов memory-store в оригинале).
#[tauri::command]
pub fn get_failed_shortcuts(
    state: tauri::State<'_, crate::AppState>,
) -> std::collections::HashMap<String, bool> {
    state.failed_shortcuts.read().unwrap().clone()
}
