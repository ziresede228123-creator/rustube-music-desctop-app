//! Глобальные горячие клавиши.
//!
//! В конфиге хранятся Electron-акселераторы оригинала
//! (`CommandOrControl+Shift+P`, `MediaPlayPause`), при регистрации они
//! конвертируются в формат Tauri (`CmdOrCtrl+Shift+P`, `MediaPlayPause`).
//! Неподдерживаемые комбинации не роняют приложение: отказ логируется,
//! а факт пишется в [`crate::AppState::failed_shortcuts`] для окна настроек.

use std::collections::HashMap;
use tauri::Manager;

/// (ключ конфига, команда для inject::execute_js)
pub fn command_map(
    shortcuts: &crate::config::ShortcutsConfig,
) -> Vec<(&'static str, String, String)> {
    let pairs: [(&'static str, &String, &str); 10] = [
        ("playPause", &shortcuts.play_pause, "playPause"),
        ("next", &shortcuts.next, "next"),
        ("previous", &shortcuts.previous, "previous"),
        ("thumbsUp", &shortcuts.thumbs_up, "toggleLike"),
        ("thumbsDown", &shortcuts.thumbs_down, "toggleDislike"),
        ("volumeUp", &shortcuts.volume_up, "volumeUp"),
        ("volumeDown", &shortcuts.volume_down, "volumeDown"),
        ("volumeMute", &shortcuts.volume_mute, "toggleMute"),
        ("toggleShuffle", &shortcuts.toggle_shuffle, "shuffle"),
        ("toggleRepeat", &shortcuts.toggle_repeat, "cycleRepeatMode"),
    ];
    pairs
        .into_iter()
        .filter(|(_, accel, _)| !accel.trim().is_empty())
        .map(|(key, accel, cmd)| (key, accel.clone(), cmd.to_string()))
        .collect()
}

/// Electron-акселератор → строка, понятная `tauri_plugin_global_shortcut`.
pub fn to_tauri_shortcut(accel: &str) -> String {
    accel
        .split('+')
        .map(|part| {
            let p = part.trim();
            match p.to_ascii_lowercase().as_str() {
                "commandorcontrol" | "cmdorctrl" | "controlorcommand" | "ctrlorcmd" => {
                    "CmdOrCtrl".to_string()
                }
                "command" | "cmd" | "meta" | "super" | "win" => "Super".to_string(),
                "control" | "ctrl" => "Ctrl".to_string(),
                "shift" => "Shift".to_string(),
                "alt" | "option" => "Alt".to_string(),
                // Медиа-клавиши Electron: MediaPlayPause/MediaNextTrack/...
                "mediaplaypause" => "MediaPlayPause".to_string(),
                "medianexttrack" => "MediaNextTrack".to_string(),
                "mediaprevioustrack" => "MediaPreviousTrack".to_string(),
                "mediastop" => "MediaStop".to_string(),
                // Прочие клавиши (буквы, цифры, F1...) оставляем как есть:
                // Tauri понимает "CmdOrCtrl+Shift+P" без переименований.
                _ => p.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Перерегистрирует все хоткеи из актуального конфига.
/// Возвращает карту «ключ конфига → зарегистрировалось ли».
pub fn register_all(
    app: &tauri::AppHandle,
    config: &crate::config::AppConfig,
) -> HashMap<String, bool> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let mut results = HashMap::new();
    let mut by_shortcut: HashMap<String, String> = HashMap::new();

    let global = app.global_shortcut();
    let _ = global.unregister_all();

    for (key, accel, command) in command_map(&config.shortcuts) {
        let converted = to_tauri_shortcut(&accel);
        match converted.parse::<tauri_plugin_global_shortcut::Shortcut>() {
            Ok(shortcut) => match global.register(shortcut.clone()) {
                Ok(()) => {
                    eprintln!("[shortcuts] {key}: {accel} -> {command} OK");
                    by_shortcut.insert(shortcut.to_string(), command);
                    results.insert(key.to_string(), true);
                }
                Err(e) => {
                    eprintln!("[shortcuts] {key}: не удалось зарегистрировать {accel}: {e}");
                    results.insert(key.to_string(), false);
                }
            },
            Err(e) => {
                eprintln!("[shortcuts] {key}: не разобран акселератор {accel:?}: {e}");
                results.insert(key.to_string(), false);
            }
        }
    }

    if let Some(state) = app.try_state::<crate::AppState>() {
        *state.shortcut_commands.write().unwrap() = by_shortcut;
        *state.failed_shortcuts.write().unwrap() = results.clone();
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_electron_accelerators() {
        assert_eq!(
            to_tauri_shortcut("CommandOrControl+Shift+P"),
            "CmdOrCtrl+Shift+P"
        );
        assert_eq!(to_tauri_shortcut("Control+Alt+Delete"), "Ctrl+Alt+Delete");
        assert_eq!(to_tauri_shortcut("Command+Q"), "Super+Q");
        assert_eq!(to_tauri_shortcut("MediaPlayPause"), "MediaPlayPause");
        assert_eq!(to_tauri_shortcut("Shift+F6"), "Shift+F6");
    }

    #[test]
    fn empty_shortcuts_skipped() {
        let cfg = crate::config::ShortcutsConfig::default();
        assert!(command_map(&cfg).is_empty());
    }
}
