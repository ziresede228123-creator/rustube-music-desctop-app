//! Состояние плеера — Rust-аналог `src/shared/playerstatestore/types.ts`
//! и `transformPlayerState` из companion-server оригинала.
//!
//! Инжект-скрипт в WebView присылает этот JSON через Tauri-команду
//! `report_player_state` раз в секунду и по событиям плеера.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VideoState {
    #[default]
    Unknown,
    Paused,
    Playing,
    Buffering,
}

impl VideoState {
    /// Числовой код, как в оригинальном API (enum VideoState: -1/0/1/2/3).
    pub fn code(self) -> i32 {
        match self {
            VideoState::Unknown => -1,
            VideoState::Paused => 0,
            VideoState::Playing => 1,
            VideoState::Buffering => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Unknown,
    None,
    All,
    One,
}

impl RepeatMode {
    pub fn code(self) -> i32 {
        match self {
            RepeatMode::Unknown => -1,
            RepeatMode::None => 0,
            RepeatMode::All => 1,
            RepeatMode::One => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LikeStatus {
    #[default]
    Unknown,
    Dislike,
    Indifferent,
    Like,
}

impl LikeStatus {
    pub fn code(self) -> i32 {
        match self {
            LikeStatus::Unknown => -1,
            LikeStatus::Dislike => 0,
            LikeStatus::Indifferent => 1,
            LikeStatus::Like => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Thumbnail {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoDetails {
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub author: String,
    pub channel_id: String,
    pub duration_seconds: u64,
    pub thumbnails: Vec<Thumbnail>,
    pub title: String,
    pub id: String,
    pub like_status: LikeStatus,
    pub video_type: String,
    pub is_live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerQueueItem {
    pub thumbnails: Vec<Thumbnail>,
    pub title: String,
    pub author: String,
    pub duration: String,
    pub selected: bool,
    pub video_id: String,
    pub counterparts: Option<Vec<PlayerQueueItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerQueue {
    pub automix_items: Vec<Option<PlayerQueueItem>>,
    pub autoplay: bool,
    pub is_generating: bool,
    pub is_infinite: bool,
    pub items: Vec<PlayerQueueItem>,
    pub repeat_mode: RepeatMode,
    pub selected_item_index: i32,
    pub shuffle_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    pub video_details: Option<VideoDetails>,
    pub playlist_id: Option<String>,
    pub track_state: VideoState,
    /// Пока всегда `null`: очередь в этой реализации берётся из публичного
    /// player API (#movie_player), где полной очереди нет. См. roadmap.
    pub queue: Option<PlayerQueue>,
    pub video_progress: f64,
    pub volume: u32,
    pub muted: bool,
    pub ad_playing: bool,
    pub has_full_metadata: bool,
    /// Shuffle/repeat вынесены сюда (в оригинале лежали внутри queue),
    /// потому что их можно надёжно достать из DOM кнопок player bar.
    #[serde(default)]
    pub shuffle_enabled: bool,
    #[serde(default)]
    pub repeat_mode: RepeatMode,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            video_details: None,
            playlist_id: None,
            track_state: VideoState::Unknown,
            queue: None,
            video_progress: 0.0,
            volume: 100,
            muted: false,
            ad_playing: false,
            has_full_metadata: false,
            shuffle_enabled: false,
            repeat_mode: RepeatMode::Unknown,
        }
    }
}

impl PlayerState {
    pub fn video_id(&self) -> Option<&str> {
        self.video_details.as_ref().map(|v| v.id.as_str())
    }

    /// Преобразование в формат companion API v1 оригинала
    /// (`transformPlayerState`): числовые enum-коды, `video`/`queue`.
    pub fn to_api_v1(&self) -> serde_json::Value {
        let video = self.video_details.as_ref().map(|v| {
            serde_json::json!({
                "author": v.author,
                "channelId": v.channel_id,
                "title": v.title,
                "album": v.album,
                "albumId": v.album_id,
                "likeStatus": v.like_status.code(),
                "thumbnails": v.thumbnails,
                "durationSeconds": v.duration_seconds,
                "id": v.id,
                "isLive": v.is_live,
                "videoType": v.video_type,
                "metadataFilled": self.has_full_metadata,
            })
        });
        let queue = self.queue.as_ref().map(|q| {
            serde_json::json!({
                "autoplay": q.autoplay,
                "items": q.items,
                "automixItems": q.automix_items,
                "isGenerating": q.is_generating,
                "isInfinite": q.is_infinite,
                "repeatMode": q.repeat_mode.code(),
                "selectedItemIndex": q.selected_item_index,
                "shuffleEnabled": q.shuffle_enabled,
            })
        });
        serde_json::json!({
            "player": {
                "trackState": self.track_state.code(),
                "videoProgress": self.video_progress,
                "volume": self.volume,
                "muted": self.muted,
                "adPlaying": self.ad_playing,
                "queue": queue,
                // Поля-расширения этой реализации (в API v1 оригинала их нет):
                "shuffleEnabled": self.shuffle_enabled,
                "repeatMode": self.repeat_mode.code(),
            },
            "video": video,
            "playlistId": self.playlist_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_v1_shape_matches_original() {
        let state = PlayerState {
            video_details: Some(VideoDetails {
                album: None,
                album_id: None,
                author: "Автор".into(),
                channel_id: "UC1".into(),
                duration_seconds: 213,
                thumbnails: vec![Thumbnail {
                    url: "https://example.com/a.jpg".into(),
                    width: 60,
                    height: 60,
                }],
                title: "Трек".into(),
                id: "abc123".into(),
                like_status: LikeStatus::Like,
                video_type: "music_audio".into(),
                is_live: false,
            }),
            track_state: VideoState::Playing,
            volume: 80,
            ..Default::default()
        };
        let v = state.to_api_v1();
        assert_eq!(v["player"]["trackState"], 1);
        assert_eq!(v["player"]["volume"], 80);
        assert_eq!(v["video"]["likeStatus"], 2);
        assert_eq!(v["video"]["title"], "Трек");
        assert_eq!(v["video"]["metadataFilled"], false);
        assert!(v["playlistId"].is_null());
    }

    #[test]
    fn state_json_roundtrip_from_hook() {
        // Такой JSON шлёт инжект-скрипт из inject.rs.
        let json = r#"{"videoDetails":{"id":"x1","title":"T","author":"A","channelId":"","durationSeconds":10,"thumbnails":[],"likeStatus":"indifferent","album":null,"albumId":null,"videoType":"music_audio","isLive":false},"playlistId":null,"trackState":"paused","queue":null,"videoProgress":1.5,"volume":50,"muted":false,"adPlaying":false,"hasFullMetadata":true,"shuffleEnabled":true,"repeatMode":"all"}"#;
        let s: PlayerState = serde_json::from_str(json).unwrap();
        assert_eq!(s.track_state, VideoState::Paused);
        assert_eq!(s.repeat_mode, RepeatMode::All);
        assert!(s.shuffle_enabled);
    }
}
