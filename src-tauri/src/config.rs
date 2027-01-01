//! Конфигурация приложения.
//!
//! Структура JSON повторяет схему `src/shared/store/schema.ts` из исходного
//! Electron-проекта ytmdesktop, поэтому при желании конфиг можно перенести
//! вручную. Хранится один файл `config.json` в каталоге конфигурации
//! (`app_config_dir` Tauri / `dirs::config_dir()/com.rustube.musicdesktop/`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_URL: &str = "https://music.youtube.com/";
/// Порт companion-server — тот же, что был в оригинале (9863).
pub const COMPANION_PORT: u16 = 9863;

#[derive(Debug, Clone, PartialEq)]
pub enum TrayIconStyle {
    Auto,
    White,
    Black,
}

impl Serialize for TrayIconStyle {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            TrayIconStyle::Auto => "auto",
            TrayIconStyle::White => "white",
            TrayIconStyle::Black => "black",
        })
    }
}

impl<'de> Deserialize<'de> for TrayIconStyle {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Принимаем и строки, и числа (0/1/2), как в оригинальной схеме.
        let v = serde_json::Value::deserialize(deserializer)?;
        Ok(match v {
            serde_json::Value::Number(n) if n.as_i64() == Some(1) => TrayIconStyle::White,
            serde_json::Value::Number(n) if n.as_i64() == Some(2) => TrayIconStyle::Black,
            serde_json::Value::String(s) if s.eq_ignore_ascii_case("white") => TrayIconStyle::White,
            serde_json::Value::String(s) if s.eq_ignore_ascii_case("black") => TrayIconStyle::Black,
            _ => TrayIconStyle::Auto,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralConfig {
    /// Оставлено для совместимости с конфигом оригинала.
    /// В Tauri/WebView этот флаг пока не применяется (см. README, roadmap).
    pub disable_hardware_acceleration: bool,
    pub hide_to_tray_on_close: bool,
    pub show_notification_on_song_change: bool,
    pub start_on_boot: bool,
    pub start_minimized: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            disable_hardware_acceleration: false,
            hide_to_tray_on_close: false,
            show_notification_on_song_change: false,
            start_on_boot: false,
            start_minimized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppearanceConfig {
    pub always_show_volume_slider: bool,
    pub custom_css_enabled: bool,
    pub custom_css_path: Option<String>,
    /// Масштаб интерфейса YouTube Music в процентах (100 = 100%).
    pub zoom: u32,
    pub tray_icon_style: TrayIconStyle,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            always_show_volume_slider: false,
            custom_css_enabled: false,
            custom_css_path: None,
            zoom: 100,
            tray_icon_style: TrayIconStyle::Auto,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaybackConfig {
    pub continue_where_you_left_off: bool,
    pub continue_where_you_left_off_paused: bool,
    pub enable_speaker_fill: bool,
    pub progress_in_taskbar: bool,
    pub ratio_volume: bool,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            continue_where_you_left_off: true,
            continue_where_you_left_off_paused: true,
            enable_speaker_fill: false,
            progress_in_taskbar: false,
            ratio_volume: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct IntegrationsConfig {
    pub companion_server_enabled: bool,
    /// Статические Bearer-токены companion-server (по одному на строку в UI).
    /// Пустой список = сервер доступен без авторизации (не рекомендуется,
    /// если открываете порт наружу). В оригинале токены шифровались через
    /// Electron safeStorage — в этой реализации они лежат в локальном
    /// `config.json`, который доступен только вашей учёной записи.
    pub companion_server_auth_tokens: Vec<String>,
    pub companion_server_cors_wildcard_enabled: bool,
    pub discord_presence_enabled: bool,
    /// ID Discord-приложения пользователя (developer portal). Без него
    /// Discord Presence не активируется.
    pub discord_client_id: Option<String>,
    pub last_fm_enabled: bool,
    pub enhanced_media_service_enabled: bool,
}

impl Default for IntegrationsConfig {
    fn default() -> Self {
        Self {
            companion_server_enabled: false,
            companion_server_auth_tokens: Vec::new(),
            companion_server_cors_wildcard_enabled: true,
            discord_presence_enabled: false,
            discord_client_id: None,
            last_fm_enabled: false,
            enhanced_media_service_enabled: true,
        }
    }
}

/// Офлайн-режим и локальная библиотека скачанных треков.
///
/// Никаких платных подписок, лицензий и пейволлов здесь нет и не будет:
/// скачивание треков и офлайн-прослушивание полностью бесплатны.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct OfflineConfig {
    /// Если YouTube Music недоступен — сразу открывать офлайн-библиотеку.
    pub auto_open_offline: bool,
    /// Свой каталог библиотеки (None/пусто — каталог данных приложения).
    pub library_dir: Option<String>,
}

impl Default for OfflineConfig {
    fn default() -> Self {
        Self {
            auto_open_offline: true,
            library_dir: None,
        }
    }
}

/// Глобальные горячие клавиши.
///
/// Формат строки совместим с Electron-акселераторами оригинала
/// (например, `CommandOrControl+Shift+P`), конвертация в формат Tauri
/// происходит в [`crate::shortcuts::to_tauri_shortcut`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ShortcutsConfig {
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub thumbs_up: String,
    pub thumbs_down: String,
    pub volume_up: String,
    pub volume_down: String,
    pub volume_mute: String,
    pub toggle_shuffle: String,
    pub toggle_repeat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct StateConfig {
    pub last_url: String,
    pub last_playlist_id: String,
    pub last_video_id: String,
    pub window_bounds: Option<WindowBounds>,
    pub window_maximized: bool,
    pub miniplayer_window_bounds: Option<WindowBounds>,
}

impl Default for StateConfig {
    fn default() -> Self {
        Self {
            last_url: DEFAULT_URL.to_string(),
            last_playlist_id: String::new(),
            last_video_id: String::new(),
            window_bounds: None,
            window_maximized: false,
            miniplayer_window_bounds: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct LastFmConfig {
    pub session_key: Option<String>,
    pub scrobble_percent: u32,
    /// Собственные API-ключи пользователя (last.fm/api/account/create).
    /// В оригинале ключи были вшиты в приложение; здесь — нет.
    pub api_key: Option<String>,
    pub api_secret: Option<String>,
}

impl Default for LastFmConfig {
    fn default() -> Self {
        Self {
            session_key: None,
            scrobble_percent: 50,
            api_key: None,
            api_secret: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct DeveloperConfig {
    pub enable_dev_tools: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct MetadataConfig {
    pub version: u32,
    pub app_version: String,
}

impl Default for MetadataConfig {
    fn default() -> Self {
        Self {
            version: 1,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub metadata: MetadataConfig,
    pub general: GeneralConfig,
    pub appearance: AppearanceConfig,
    pub playback: PlaybackConfig,
    pub integrations: IntegrationsConfig,
    pub shortcuts: ShortcutsConfig,
    pub state: StateConfig,
    pub offline: OfflineConfig,
    pub lastfm: LastFmConfig,
    pub developer: DeveloperConfig,
}

impl AppConfig {
    /// URL, с которого открывать главное окно при старте.
    pub fn start_url(&self) -> String {
        if self.playback.continue_where_you_left_off
            && self
                .state
                .last_url
                .starts_with("https://music.youtube.com/")
        {
            self.state.last_url.clone()
        } else {
            DEFAULT_URL.to_string()
        }
    }
}

/// Путь к файлу конфига: `<config_dir>/com.rustube.musicdesktop/config.json`.
pub fn default_config_path() -> PathBuf {
    let base = dirs::config_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("com.rustube.musicdesktop").join("config.json")
}

pub fn load_config(path: &std::path::Path) -> AppConfig {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!(
                "[config] не удалось разобрать {path:?}: {e}, использую значения по умолчанию"
            );
            AppConfig::default()
        }),
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(path: &std::path::Path, config: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_original() {
        let c = AppConfig::default();
        assert_eq!(c.state.last_url, "https://music.youtube.com/");
        assert_eq!(c.appearance.zoom, 100);
        assert_eq!(c.lastfm.scrobble_percent, 50);
        assert!(c.playback.continue_where_you_left_off);
        assert!(c.integrations.enhanced_media_service_enabled);
        assert!(!c.integrations.companion_server_enabled);
        assert!(c.offline.auto_open_offline);
        assert!(c.offline.library_dir.is_none());
    }

    #[test]
    fn json_roundtrip_and_legacy_tray_style() {
        let legacy = r#"{"appearance":{"trayIconStyle":1,"zoom":90}}"#;
        let c: AppConfig = serde_json::from_str(legacy).unwrap();
        assert_eq!(c.appearance.tray_icon_style, TrayIconStyle::White);
        assert_eq!(c.appearance.zoom, 90);
        let text = serde_json::to_string(&c).unwrap();
        let back: AppConfig = serde_json::from_str(&text).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn start_url_respects_continue_flag() {
        let mut c = AppConfig::default();
        c.state.last_url = "https://music.youtube.com/playlist?list=WL".into();
        assert!(c.start_url().contains("list=WL"));
        c.playback.continue_where_you_left_off = false;
        assert_eq!(c.start_url(), DEFAULT_URL);
    }
}
