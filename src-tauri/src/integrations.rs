//! Интеграции: Discord Rich Presence (IPC) и Last.fm scrobble.
//!
//! Обе интеграции — best-effort и полностью отключаются по умолчанию.
//! Discord: минимальный клиент локального IPC Discord (без discord-rpc
//! крейта и его тяжёлых зависимостей). На Linux/macOS — Unix-сокет,
//! на Windows именованные каналы пока не реализованы (лог-предупреждение).
//! Требуется собственный `discordClientId` пользователя.
//!
//! Last.fm: подпись запросов по алгоритму API (сортировка ключей + MD5),
//! получение сессии по токену из браузера и `track.scrobble` при
//! достижении заданного процента трека. API-ключи задаёт пользователь.

use crate::player_state::{PlayerState, VideoState};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::watch;

pub type SharedConfig = Arc<RwLock<crate::config::AppConfig>>;

// ---------------------------------------------------------------------------
// Discord Rich Presence
// ---------------------------------------------------------------------------

pub fn encode_frame(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub fn decode_frame_header(buf: &[u8]) -> Option<(u32, u32)> {
    if buf.len() < 8 {
        return None;
    }
    let opcode = u32::from_le_bytes(buf[0..4].try_into().ok()?);
    let len = u32::from_le_bytes(buf[4..8].try_into().ok()?);
    Some((opcode, len))
}

fn discord_activity_payload(
    pid: u32,
    state: &PlayerState,
    track_started_ms: i64,
) -> serde_json::Value {
    let activity = state.video_details.as_ref().map(|v| {
        let mut act = serde_json::json!({
            "details": v.title,
            "state": v.author,
            "instance": false,
        });
        if state.track_state == VideoState::Playing && track_started_ms > 0 {
            act["timestamps"] = serde_json::json!({"start": track_started_ms});
        }
        act
    });
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": activity },
        "nonce": format!("{}", track_started_ms),
    })
}

pub fn spawn_discord_worker(config: SharedConfig, rx: watch::Receiver<PlayerState>) {
    tokio::spawn(async move {
        #[cfg(not(unix))]
        {
            let _ = (&config, &rx);
            eprintln!("[discord] Windows IPC пока не поддерживается, интеграция пропущена");
        }
        #[cfg(unix)]
        discord_worker_unix(config, rx).await;
    });
}

#[cfg(unix)]
async fn discord_worker_unix(config: SharedConfig, mut rx: watch::Receiver<PlayerState>) {
    use tokio::io::AsyncWriteExt;

    let mut track_started_ms: i64 = 0;
    let mut current_video = String::new();
    let mut stream: Option<tokio::net::UnixStream> = None;

    loop {
        if rx.changed().await.is_err() {
            break;
        }
        // Отдельный scope: std-guard не должен жить через await (Send).
        let (enabled, client_id) = {
            let cfg = config.read().unwrap();
            (
                cfg.integrations.discord_presence_enabled,
                cfg.integrations
                    .discord_client_id
                    .clone()
                    .filter(|s| !s.trim().is_empty()),
            )
        };
        let state = (*rx.borrow()).clone();
        let video_id = state.video_id().unwrap_or("").to_string();
        if video_id != current_video {
            current_video = video_id;
            track_started_ms = now_ms();
        }

        if !enabled || client_id.is_none() {
            stream = None;
            continue;
        }
        let client_id = client_id.unwrap();

        if stream.is_none() {
            match connect_discord(&client_id).await {
                Ok(s) => stream = Some(s),
                Err(e) => {
                    eprintln!("[discord] нет соединения: {e} (повтор через 10 c)");
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
            }
        }

        let payload = discord_activity_payload(
            std::process::id(),
            &state,
            if state.track_state == VideoState::Playing {
                track_started_ms
            } else {
                0
            },
        );
        let frame = encode_frame(1, payload.to_string().as_bytes());
        if let Some(s) = stream.as_mut() {
            if s.write_all(&frame).await.is_err() {
                eprintln!("[discord] соединение разорвано, переподключение");
                stream = None;
            }
        }
    }
}

#[cfg(unix)]
async fn connect_discord(client_id: &str) -> Result<tokio::net::UnixStream, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let mut last_err = String::new();
    for i in 0..10 {
        let path = format!("{runtime}/discord-ipc-{i}");
        match tokio::net::UnixStream::connect(&path).await {
            Ok(mut stream) => {
                let hello = serde_json::json!({"v": 1, "client_id": client_id});
                stream
                    .write_all(&encode_frame(0, hello.to_string().as_bytes()))
                    .await
                    .map_err(|e| e.to_string())?;
                let mut header = [0u8; 8];
                stream
                    .read_exact(&mut header)
                    .await
                    .map_err(|e| e.to_string())?;
                let (_op, len) = decode_frame_header(&header).ok_or("bad frame")?;
                let mut body = vec![0u8; len as usize];
                stream
                    .read_exact(&mut body)
                    .await
                    .map_err(|e| e.to_string())?;
                return Ok(stream);
            }
            Err(e) => last_err = format!("{path}: {e}"),
        }
    }
    Err(last_err)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Last.fm
// ---------------------------------------------------------------------------

/// Подпись запроса Last.fm: `key+value` по отсортированным ключам (без
/// `format`/`callback`) + secret, MD5 hex. См. https://www.last.fm/api/authspec
pub fn lastfm_sign(params: &HashMap<String, String>, secret: &str) -> String {
    let mut keys: Vec<&String> = params
        .keys()
        .filter(|k| *k != "format" && *k != "callback" && *k != "api_sig")
        .collect();
    keys.sort();
    let mut s = String::new();
    for k in keys {
        s.push_str(k);
        s.push_str(&params[k]);
    }
    s.push_str(secret);
    format!("{:x}", md5::compute(s.as_bytes()))
}

/// URL авторизации приложения на Last.fm.
#[allow(dead_code)]
pub fn lastfm_auth_url(api_key: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={api_key}")
}

/// Условие скроббла: прослушан заданный процент трека и минимум 30 секунд
/// (правило самого Last.fm — трек не короче 30 c и не только превью).
pub fn should_scrobble(progress: f64, duration: u64, percent: u32) -> bool {
    if duration < 30 || progress < 30.0 {
        return false;
    }
    let pct = percent.clamp(1, 100) as f64;
    progress >= (duration as f64) * pct / 100.0
}

async fn lastfm_post(
    client: &reqwest::Client,
    mut params: HashMap<String, String>,
    secret: &str,
) -> Result<serde_json::Value, String> {
    params.insert("api_sig".into(), lastfm_sign(&params, secret));
    params.insert("format".into(), "json".into());
    let resp = client
        .post("https://ws.audioscrobbler.com/2.0/")
        .form(&params)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let text = resp.text().await.map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| format!("{e}: {text}"))
}

/// Обменивает одноразовый токен (после авторизации пользователем в браузере)
/// на постоянную сессию.
#[allow(dead_code)]
pub async fn lastfm_get_session(
    client: &reqwest::Client,
    api_key: &str,
    api_secret: &str,
    token: &str,
) -> Result<String, String> {
    let mut p = HashMap::new();
    p.insert("method".into(), "auth.getSession".into());
    p.insert("api_key".into(), api_key.to_string());
    p.insert("token".into(), token.to_string());
    let v = lastfm_post(client, p, api_secret).await?;
    v.get("session")
        .and_then(|s| s.get("key"))
        .and_then(|k| k.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("нет session.key в ответе: {v}"))
}

pub fn spawn_lastfm_worker(config: SharedConfig, mut rx: watch::Receiver<PlayerState>) {
    tokio::spawn(async move {
        let client = reqwest::Client::new();
        let mut scrobbled_for = String::new();
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let state = (*rx.borrow_and_update()).clone();
            // Отдельный scope: std RwLock guard не должен жить через await (Send).
            let extracted = {
                let cfg = config.read().unwrap();
                if !cfg.integrations.last_fm_enabled {
                    None
                } else {
                    match (
                        cfg.lastfm.api_key.clone(),
                        cfg.lastfm.api_secret.clone(),
                        cfg.lastfm.session_key.clone(),
                    ) {
                        (Some(k), Some(s), Some(sk)) => {
                            Some((k, s, sk, cfg.lastfm.scrobble_percent))
                        }
                        _ => None,
                    }
                }
            };
            let Some((api_key, api_secret, session_key, percent)) = extracted else {
                continue;
            };

            let Some(video) = state.video_details.clone() else {
                continue;
            };
            if video.id == scrobbled_for {
                continue;
            }
            if state.track_state != VideoState::Playing
                || !should_scrobble(state.video_progress, video.duration_seconds, percent)
            {
                continue;
            }
            let mut p = HashMap::new();
            p.insert("method".into(), "track.scrobble".into());
            p.insert("api_key".into(), api_key.clone());
            p.insert("sk".into(), session_key.clone());
            p.insert("track".into(), video.title.clone());
            p.insert("artist".into(), video.author.clone());
            p.insert("timestamp".into(), (now_ms() / 1000).to_string());
            match lastfm_post(&client, p, &api_secret).await {
                Ok(_) => {
                    eprintln!("[lastfm] скроббл: {} — {}", video.author, video.title);
                    scrobbled_for = video.id.clone();
                }
                Err(e) => eprintln!("[lastfm] ошибка скроббла: {e}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_roundtrip_header() {
        let frame = encode_frame(1, b"{}");
        assert_eq!(decode_frame_header(&frame), Some((1, 2)));
        assert_eq!(decode_frame_header(&frame[..4]), None);
    }

    #[test]
    fn scrobble_threshold() {
        assert!(should_scrobble(100.0, 200, 50));
        assert!(!should_scrobble(99.0, 200, 50));
        assert!(!should_scrobble(100.0, 20, 50)); // слишком короткая превьюшка
        assert!(!should_scrobble(10.0, 200, 50));
    }

    #[test]
    fn sign_is_stable_and_secret_sensitive() {
        let mut p = HashMap::new();
        p.insert("method".into(), "auth.getSession".into());
        p.insert("api_key".into(), "KEY".into());
        p.insert("token".into(), "TOK".into());
        let a = lastfm_sign(&p, "secret1");
        let b = lastfm_sign(&p, "secret2");
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        // format не должна влиять на подпись.
        p.insert("format".into(), "json".into());
        assert_eq!(a, lastfm_sign(&p, "secret1"));
    }
}
