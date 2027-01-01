//! Tauri-команды, доступные локальным окнам (settings/miniplayer)
//! и — только для `report_player_state` — инжект-скрипту из главного окна.

use crate::config::AppConfig;
use crate::library::{self, LibraryIndex, Track};
use crate::player_state::PlayerState;
use crate::AppState;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

type CmdResult<T> = Result<T, String>;

/// Защита локальных команд: удалённая страница (главное окно с https-URL)
/// не должна дёргать настройки, импорт, удаление файлов и т.п.
fn ensure_local(window: &WebviewWindow) -> CmdResult<()> {
    let remote = window
        .url()
        .ok()
        .map(|u| u.scheme() == "https")
        .unwrap_or(false);
    if window.label() == "main" && remote {
        return Err("команда доступна только локальным окнам приложения".into());
    }
    Ok(())
}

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
    window: WebviewWindow,
    state: tauri::State<'_, crate::AppState>,
    config: AppConfig,
) -> CmdResult<()> {
    ensure_local(&window)?;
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
    window: WebviewWindow,
    state: tauri::State<'_, crate::AppState>,
) -> CmdResult<AppConfig> {
    ensure_local(&window)?;
    let config = AppConfig::default();
    save_config(app.clone(), window, state, config.clone())?;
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
        // «Продолжить с места» имеет смысл только для онлайн-страницы:
        // офлайн-треки из локальной библиотеки сюда не пишем.
        let saved_url = window
            .url()
            .ok()
            .filter(|u| u.host_str() == Some("music.youtube.com"))
            .map(|u| u.to_string());
        if let Some(u) = saved_url {
            let mut cfg = state.config.write().unwrap();
            cfg.state.last_video_id = new_video_id.clone().unwrap_or_default();
            cfg.state.last_playlist_id = payload.playlist_id.clone().unwrap_or_default();
            cfg.state.last_url = u;
            let cfg_clone = cfg.clone();
            drop(cfg);
            let _ = crate::config::save_config(&state.config_path, &cfg_clone);
        }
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

// ---------------------------------------------------------------------------
// Офлайн-библиотека, скачивание и переключение режимов
// ---------------------------------------------------------------------------

/// Список треков офлайн-библиотеки.
#[tauri::command]
pub fn get_library(state: tauri::State<'_, AppState>) -> LibraryIndex {
    state.library.read().unwrap().clone()
}

/// Пересканировать папку библиотеки: подхватывает файлы, которые
/// пользователь скопировал туда вручную.
#[tauri::command]
pub fn refresh_library(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> CmdResult<LibraryIndex> {
    ensure_local(&window)?;
    let dir = state.library_dir.clone();
    let added = {
        let mut guard = state.library.write().unwrap();
        let added = library::scan_dir(&dir, &mut guard);
        library::save_index(&dir, &guard)
            .map_err(|e| format!("не удалось сохранить индекс библиотеки: {e}"))?;
        added
    };
    let _ = app.emit("library-changed", serde_json::json!({ "added": added }));
    Ok(state.library.read().unwrap().clone())
}

/// Импорт своих аудиофайлов через системный диалог (копирует в библиотеку).
#[tauri::command]
pub async fn import_audio_files(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> CmdResult<LibraryIndex> {
    ensure_local(&window)?;
    use tauri_plugin_dialog::DialogExt;

    // Системный диалог блокирующий — открываем его в отдельном потоке,
    // чтобы не блокировать async-раннер.
    let app2 = app.clone();
    let paths = tauri::async_runtime::spawn_blocking(move || {
        app2.dialog()
            .file()
            .set_title("Импорт аудиофайлов в офлайн-библиотеку")
            .add_filter("Аудиофайлы", library::AUDIO_EXTS)
            .blocking_pick_files()
    })
    .await
    .map_err(|e| format!("диалог выбора файлов упал: {e}"))?;
    let Some(paths) = paths else {
        return Ok(state.library.read().unwrap().clone());
    };

    let dir = state.library_dir.clone();
    let mut added = 0usize;
    for fp in paths {
        let Ok(src) = fp.into_path() else { continue };
        if !library::is_audio_path(&src) {
            continue;
        }
        let mut guard = state.library.write().unwrap();
        if library::import_file(&dir, &mut guard, &src).is_some() {
            added += 1;
        }
    }
    {
        let guard = state.library.write().unwrap();
        library::save_index(&dir, &guard)
            .map_err(|e| format!("не удалось сохранить индекс библиотеки: {e}"))?;
    }
    let _ = app.emit("library-changed", serde_json::json!({ "added": added }));
    Ok(state.library.read().unwrap().clone())
}

/// Открыть папку библиотеки в файловом менеджере.
#[tauri::command]
pub fn open_library_folder(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> CmdResult<()> {
    ensure_local(&window)?;
    use tauri_plugin_opener::OpenerExt;
    let dir = state.library_dir.clone();
    let _ = std::fs::create_dir_all(&dir);
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// Удалить трек из библиотеки (вместе с файлом и обложкой).
#[tauri::command]
pub fn delete_track(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, AppState>,
    id: String,
) -> CmdResult<()> {
    ensure_local(&window)?;
    let dir = state.library_dir.clone();
    let removed = {
        let mut guard = state.library.write().unwrap();
        let removed = library::delete_track(&dir, &mut guard, &id);
        if removed {
            let _ = library::save_index(&dir, &guard);
        }
        removed
    };
    if removed {
        let _ = app.emit("library-changed", serde_json::json!({ "removed": id }));
    }
    Ok(())
}

/// Базовый URL локального медиа-сервера (`http://127.0.0.1:<port>`).
#[tauri::command]
pub fn get_media_base(state: tauri::State<'_, AppState>) -> Option<String> {
    state
        .media_port
        .read()
        .unwrap()
        .map(|p| format!("http://127.0.0.1:{p}"))
}

/// Доступен ли YouTube Music прямо сейчас (по данным фонового монитора).
#[tauri::command]
pub fn get_online_status(state: tauri::State<'_, AppState>) -> bool {
    *state.online.read().unwrap()
}

/// Проверить соединение и, если YouTube Music доступен, открыть онлайн-версию.
/// Возвращает false, если сети всё ещё нет (окно остаётся офлайн).
#[tauri::command]
pub async fn open_online(app: AppHandle, window: WebviewWindow) -> CmdResult<bool> {
    ensure_local(&window)?;
    let online = tauri::async_runtime::spawn_blocking(|| {
        crate::offline::probe_online(Duration::from_secs(3))
    })
    .await
    .map_err(|e| format!("задача проверки соединения упала: {e}"))?;
    if let Some(state) = app.try_state::<AppState>() {
        *state.online.write().unwrap() = online;
    }
    let _ = app.emit(
        "connectivity-changed",
        serde_json::json!({ "online": online }),
    );
    if online {
        crate::offline::switch_mode_from_worker(&app, crate::AppMode::Online)?;
    }
    Ok(online)
}

/// Принудительно открыть офлайн-библиотеку.
#[tauri::command]
pub async fn open_offline(app: AppHandle, window: WebviewWindow) -> CmdResult<()> {
    ensure_local(&window)?;
    crate::offline::switch_mode_from_worker(&app, crate::AppMode::Offline)
}

/// Скачивает текущий трек YouTube Music в офлайн-библиотеку (через yt-dlp).
/// Вызывается из инжект-скрипта онлайн-страницы и из трея.
///
/// Скачивание полностью бесплатное: никаких проверок подписки,
/// лицензий или пейволла здесь нет.
#[tauri::command]
pub async fn download_current_track(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    video_id: String,
    title: String,
    author: String,
    duration_seconds: u64,
) -> CmdResult<Track> {
    let dir = state.library_dir.clone();
    let index = state.library.clone();
    let (video_id, title, author) = (video_id, title, author);

    let result = tauri::async_runtime::spawn_blocking(move || {
        // Снимок индекса, чтобы не держать блокировку, пока yt-dlp качает.
        let mut snapshot = index.read().unwrap().clone();
        match library::download_track(&dir, &mut snapshot, &video_id, &title, &author, duration_seconds) {
            Ok(track) => {
                let mut guard = index.write().unwrap();
                if guard.find(&track.id).is_none() {
                    guard.tracks.push(track.clone());
                }
                let _ = library::save_index(&dir, &guard);
                Ok(track)
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|e| format!("задача скачивания упала: {e}"))?;

    match result {
        Ok(track) => {
            let _ = app.emit("library-changed", serde_json::json!({ "added": 1 }));
            Ok(track)
        }
        Err(e) => Err(e),
    }
}

/// То же, что `download_current_track`, но для трея: берёт трек из состояния
/// плеера и запускает скачивание в фоне.
pub fn spawn_download_current(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let player = state.player.read().unwrap().clone();
    let Some(video) = player.video_details.clone() else {
        eprintln!("[download] нечего скачивать: плеер пуст");
        return;
    };
    if video.id.is_empty() {
        return;
    }
    let app = app.clone();
    let dir = state.library_dir.clone();
    let index = state.library.clone();
    let (video_id, title, author, duration) = (
        video.id.clone(),
        video.title.clone(),
        video.author.clone(),
        video.duration_seconds,
    );
    tauri::async_runtime::spawn_blocking(move || {
        let mut snapshot = index.read().unwrap().clone();
        match library::download_track(&dir, &mut snapshot, &video_id, &title, &author, duration) {
            Ok(track) => {
                let mut guard = index.write().unwrap();
                if guard.find(&track.id).is_none() {
                    guard.tracks.push(track.clone());
                }
                let _ = library::save_index(&dir, &guard);
                let _ = app.emit("library-changed", serde_json::json!({ "added": 1 }));
                eprintln!("[download] сохранено в офлайн-библиотеку: {}", track.title);
            }
            Err(e) => eprintln!("[download] ошибка: {e}"),
        }
    });
}
