//! Офлайн-библиотека: скачанные и импортированные треки + локальный
//! медиа-сервер, который отдаёт аудиофайлы и обложки окнам приложения.
//!
//! Как это работает:
//! - треки лежат в каталоге библиотеки (`library/audio`, `library/covers`),
//!   список — в `library/library.json`;
//! - скачать трек из YouTube Music можно кнопкой «⬇» в онлайн-окне
//!   (используется внешний `yt-dlp`, если он установлен) — либо просто
//!   импортировать свои аудиофайлы;
//! - офлайн-окно играет файлы через `<audio>`, а Rust отдаёт их по
//!   локальному HTTP на `127.0.0.1:<случайный порт>` с поддержкой Range
//!   (нужно для перемотки).
//!
//! Скачивание и офлайн-режим бесплатны: в этом модуле нет никаких
//! проверок подписки, лицензии или пейволла.

use crate::config::AppConfig;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Расширения, которые считаем аудиофайлами.
pub const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "flac", "ogg", "opus", "wav", "aac", "webm"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub title: String,
    pub author: String,
    pub album: String,
    /// Длительность в секундах (0 — неизвестна).
    pub duration: u64,
    /// Путь к аудиофайлу относительно каталога библиотеки ("/" как разделитель).
    pub file: String,
    /// Путь к обложке относительно каталога библиотеки.
    pub cover: Option<String>,
    pub added_at: u64,
    /// "youtube" — скачано кнопкой из онлайн-режима, "import" — свой файл.
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LibraryIndex {
    pub version: u32,
    pub tracks: Vec<Track>,
}

impl LibraryIndex {
    pub fn find(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
}

/// Каталог библиотеки: из конфига или каталог данных приложения.
pub fn library_dir(config: &AppConfig) -> PathBuf {
    if let Some(dir) = config
        .offline
        .library_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return PathBuf::from(dir);
    }
    let base = dirs::data_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("com.rustube.musicdesktop").join("library")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn gen_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("t{nanos:x}{:x}{n:x}", std::process::id())
}

pub fn audio_dir(dir: &Path) -> PathBuf {
    dir.join("audio")
}
pub fn covers_dir(dir: &Path) -> PathBuf {
    dir.join("covers")
}
pub fn index_path(dir: &Path) -> PathBuf {
    dir.join("library.json")
}

pub fn ensure_dirs(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(audio_dir(dir))?;
    std::fs::create_dir_all(covers_dir(dir))?;
    Ok(())
}

pub fn is_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.iter().any(|a| e.eq_ignore_ascii_case(a)))
        .unwrap_or(false)
}

pub fn load_index(dir: &Path) -> LibraryIndex {
    let mut idx: LibraryIndex = std::fs::read_to_string(index_path(dir))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // Файлы могли удалить руками — убираем «мёртвые» записи.
    idx.tracks.retain(|t| dir.join(&t.file).is_file());
    idx
}

pub fn save_index(dir: &Path, index: &LibraryIndex) -> std::io::Result<()> {
    if let Some(p) = index_path(dir).parent() {
        std::fs::create_dir_all(p)?;
    }
    let text = serde_json::to_string_pretty(index)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(index_path(dir), text)
}

// ---------------------------------------------------------------------------
// Метаданные файлов (теги + обложка)
// ---------------------------------------------------------------------------

pub struct FileMeta {
    pub title: Option<String>,
    pub author: Option<String>,
    pub album: Option<String>,
    pub duration: u64,
    pub cover: Option<(Vec<u8>, String)>,
}

/// Достаёт теги и встроенную обложку из аудиофайла. Ошибки не критичны:
/// без тегов трек всё равно попадёт в библиотеку (имя — из файла).
pub fn read_file_meta(path: &Path) -> FileMeta {
    use lofty::file::AudioFile;
    use lofty::prelude::*;

    let mut meta = FileMeta {
        title: None,
        author: None,
        album: None,
        duration: 0,
        cover: None,
    };
    if let Ok(tagged) = lofty::read_from_path(path) {
        meta.duration = tagged.properties().duration().as_secs();
        if let Some(tag) = tagged.primary_tag() {
            meta.title = tag.title().map(|s| s.into_owned());
            meta.author = tag.artist().map(|s| s.into_owned());
            meta.album = tag.album().map(|s| s.into_owned());
            if let Some(pic) = tag.pictures().first() {
                let mime = pic.mime_type().map(|m| m.as_str()).unwrap_or("image/jpeg");
                let ext = match mime {
                    "image/png" => "png",
                    "image/webp" => "webp",
                    _ => "jpg",
                };
                meta.cover = Some((pic.data().to_vec(), ext.to_string()));
            }
        }
    }
    meta
}

fn clean(s: Option<String>, fallback: &str) -> String {
    match s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        Some(v) => v,
        None => fallback.to_string(),
    }
}

/// Собирает запись трека из уже лежащего в библиотеке аудиофайла.
fn build_track(
    dir: &Path,
    audio_file: &Path,
    id: String,
    source: &str,
    fallback_title: &str,
    fallback_author: &str,
) -> Track {
    let rel = audio_file
        .strip_prefix(dir)
        .unwrap_or(audio_file)
        .to_string_lossy()
        .replace('\\', "/");
    let meta = read_file_meta(audio_file);
    let cover = meta.cover.and_then(|(bytes, ext)| {
        let name = format!("{id}.{ext}");
        let p = covers_dir(dir).join(&name);
        std::fs::write(&p, &bytes).ok()?;
        Some(format!("covers/{name}"))
    });
    Track {
        id,
        title: clean(meta.title, fallback_title),
        author: clean(meta.author, fallback_author),
        album: clean(meta.album, ""),
        duration: meta.duration,
        file: rel,
        cover,
        added_at: now_secs(),
        source: source.to_string(),
    }
}

/// Импортирует свой аудиофайл: копирует в `library/audio`, читает теги,
/// добавляет запись в индекс (индекс сохраняет вызывающий код).
pub fn import_file(dir: &Path, index: &mut LibraryIndex, src: &Path) -> Option<Track> {
    if !is_audio_path(src) {
        return None;
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp3")
        .to_ascii_lowercase();
    if ensure_dirs(dir).is_err() {
        return None;
    }
    let mut id = gen_id();
    while index.find(&id).is_some() {
        id = gen_id();
    }
    let dst = audio_dir(dir).join(format!("{id}.{ext}"));
    if std::fs::copy(src, &dst).is_err() {
        return None;
    }
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Без названия")
        .to_string();
    let track = build_track(dir, &dst, id, "import", &stem, "");
    index.tracks.push(track.clone());
    Some(track)
}

/// Сканирует `library/audio` и добавляет файлы, которых ещё нет в индекте
/// (например, скопированных пользователем вручную). Возвращает число новых.
pub fn scan_dir(dir: &Path, index: &mut LibraryIndex) -> usize {
    let rd = match std::fs::read_dir(audio_dir(dir)) {
        Ok(rd) => rd,
        Err(_) => return 0,
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_audio_path(p))
        .collect();
    files.sort();
    let mut added = 0;
    for path in files {
        let rel = path
            .strip_prefix(dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if index.tracks.iter().any(|t| t.file == rel) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("track")
            .to_string();
        let mut id = stem.clone();
        let mut n = 1;
        while index.find(&id).is_some() {
            n += 1;
            id = format!("{stem}-{n}");
        }
        let title_fallback = stem.replace('_', " ");
        let track = build_track(dir, &path, id, "import", &title_fallback, "");
        index.tracks.push(track);
        added += 1;
    }
    added
}

/// Удаляет трек из индекса и с диска.
pub fn delete_track(dir: &Path, index: &mut LibraryIndex, id: &str) -> bool {
    let Some(pos) = index.tracks.iter().position(|t| t.id == id) else {
        return false;
    };
    let track = index.tracks.remove(pos);
    let _ = std::fs::remove_file(dir.join(&track.file));
    if let Some(cover) = &track.cover {
        let _ = std::fs::remove_file(dir.join(cover));
    }
    true
}

// ---------------------------------------------------------------------------
// Скачивание треков (yt-dlp, бесплатно и без всяких подписок)
// ---------------------------------------------------------------------------

/// Ищет `yt-dlp` в PATH и типичных местах установки.
pub fn find_ytdlp() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let cand = dir.join(exe);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let mut extra: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        extra.push(home.join(".local/bin").join(exe));
        extra.push(home.join("bin").join(exe));
        extra.push(home.join(".cargo/bin").join(exe));
        #[cfg(windows)]
        if let Some(local) = dirs::data_local_dir() {
            extra.push(local.join("Microsoft").join("WinGet").join("Links").join(exe));
        }
    }
    extra.push(PathBuf::from("/opt/homebrew/bin/yt-dlp"));
    extra.push(PathBuf::from("/usr/local/bin/yt-dlp"));
    extra.push(PathBuf::from("/usr/bin/yt-dlp"));
    extra.push(PathBuf::from("/snap/bin/yt-dlp"));
    extra.push(PathBuf::from("/var/lib/flatpak/exports/bin/yt-dlp"));
    for cand in extra {
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Скачивает трек YouTube Music в библиотеку через yt-dlp.
///
/// Никаких проверок подписки/лицензии: функция доступна всем и всегда.
/// Возвращает готовую запись [`Track`] (уже добавленную в `index`).
pub fn download_track(
    dir: &Path,
    index: &mut LibraryIndex,
    video_id: &str,
    title: &str,
    author: &str,
    duration: u64,
) -> Result<Track, String> {
    if video_id.trim().is_empty() {
        return Err("нет videoId текущего трека".into());
    }
    if let Some(existing) = index.find(video_id) {
        return Ok(existing.clone());
    }
    ensure_dirs(dir).map_err(|e| format!("не удалось создать каталог библиотеки: {e}"))?;
    let ytdlp = find_ytdlp().ok_or_else(|| {
        "yt-dlp не найден. Установите его (https://github.com/yt-dlp/yt-dlp) — \
         или просто скопируйте аудиофайлы в папку библиотеки и нажмите «Обновить»."
            .to_string()
    })?;

    let out_tpl = audio_dir(dir).join("%(id)s.%(ext)s");
    let url = format!("https://music.youtube.com/watch?v={video_id}");
    let output = std::process::Command::new(&ytdlp)
        .arg("--no-playlist")
        .arg("-f")
        .arg("bestaudio/best")
        .arg("--no-warnings")
        .arg("--socket-timeout")
        .arg("20")
        .arg("-o")
        .arg(&out_tpl)
        .arg(&url)
        .output()
        .map_err(|e| format!("не удалось запустить yt-dlp: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let tail: Vec<&str> = err.lines().rev().take(3).collect();
        return Err(format!("yt-dlp завершился с ошибкой: {}", tail.join(" | ")));
    }

    // Ищем скачанный файл <video_id>.* в audio/.
    let mut found: Option<PathBuf> = None;
    if let Ok(rd) = std::fs::read_dir(audio_dir(dir)) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file()
                && is_audio_path(&p)
                && p.file_stem().and_then(|s| s.to_str()) == Some(video_id)
            {
                found = Some(p);
                break;
            }
        }
    }
    let file = found.ok_or_else(|| {
        "yt-dlp отработал, но готовый файл не найден в папке audio".to_string()
    })?;

    let mut track = build_track(dir, &file, video_id.to_string(), "youtube", title, author);
    if track.duration == 0 && duration > 0 {
        track.duration = duration;
    }
    index.tracks.push(track.clone());
    Ok(track)
}

// ---------------------------------------------------------------------------
// Локальный медиа-сервер для офлайн-окна (только 127.0.0.1)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct MediaState {
    pub dir: Arc<PathBuf>,
    pub index: Arc<RwLock<LibraryIndex>>,
}

/// Поднимает крошечный HTTP-сервер на 127.0.0.1 со случайным портом.
/// Возвращает порт (None — не получилось).
pub fn start_media_server(dir: PathBuf, index: Arc<RwLock<LibraryIndex>>) -> Option<u16> {
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<Option<u16>>();
    let dir = Arc::new(dir);
    tauri::async_runtime::spawn(async move {
        let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[media] не удалось открыть локальный медиа-сервер: {e}");
                let _ = tx.send(None);
                return;
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let _ = tx.send(Some(port));
        let state = MediaState { dir, index };
        let app = axum::Router::new()
            .route("/health", axum::routing::get(|| async { "ok" }))
            .route("/track/:id", axum::routing::get(track_handler))
            .route("/cover/:id", axum::routing::get(cover_handler))
            .with_state(state);
        eprintln!("[media] локальный медиа-сервер: http://127.0.0.1:{port}");
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("[media] медиа-сервер остановлен: {e}");
        }
    });
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .ok()
        .flatten()
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp3") => "audio/mpeg",
        Some("m4a") | Some("aac") | Some("mp4") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("webm") => "audio/webm",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn parse_range(value: &str) -> Option<(u64, u64)> {
    let v = value.trim().strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let start: u64 = a.trim().parse().ok()?;
    let end: u64 = if b.trim().is_empty() {
        u64::MAX
    } else {
        b.trim().parse().ok()?
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn safe_join(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    if rel.is_absolute() {
        return None;
    }
    for c in rel.components() {
        if matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return None;
        }
    }
    Some(dir.join(rel))
}

async fn serve_file(path: PathBuf, headers: axum::http::HeaderMap) -> axum::response::Response {
    use axum::http::{header, StatusCode};
    use axum::response::IntoResponse;
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) => m,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let size = meta.len();
    if size == 0 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_range);
    let (start, end) = match range {
        Some((s, e)) => (s.min(size - 1), e.min(size - 1)),
        None => (0, size - 1),
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let mut file = file;
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let len = end.saturating_sub(start) + 1;
    let stream = tokio_util::io::ReaderStream::new(file.take(len));
    let body = axum::body::Body::from_stream(stream);
    let mut resp = axum::response::Response::new(body);
    if range.is_some() {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    {
        let h = resp.headers_mut();
        h.insert(header::CONTENT_TYPE, mime_for(&path).parse().unwrap());
        h.insert(header::ACCEPT_RANGES, "bytes".parse().unwrap());
        h.insert(header::CONTENT_LENGTH, len.to_string().parse().unwrap());
        if range.is_some() {
            h.insert(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{size}").parse().unwrap(),
            );
        }
    }
    resp
}

async fn track_handler(
    axum::extract::State(state): axum::extract::State<MediaState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let rel = state.index.read().unwrap().find(&id).map(|t| t.file.clone());
    let Some(rel) = rel else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    match safe_join(&state.dir, &rel) {
        Some(p) => serve_file(p, headers).await,
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn cover_handler(
    axum::extract::State(state): axum::extract::State<MediaState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let rel = state
        .index
        .read()
        .unwrap()
        .find(&id)
        .and_then(|t| t.cover.clone());
    let Some(rel) = rel else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };
    match safe_join(&state.dir, &rel) {
        Some(p) => serve_file(p, headers).await,
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustube-lib-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn range_parsing() {
        assert_eq!(parse_range("bytes=0-99"), Some((0, 99)));
        assert_eq!(parse_range("bytes=100-"), Some((100, u64::MAX)));
        assert_eq!(parse_range("bytes=abc"), None);
        assert_eq!(parse_range("items=0-1"), None);
        assert_eq!(parse_range("bytes=9-2"), None);
    }

    #[test]
    fn safe_join_rejects_traversal() {
        let dir = Path::new("/tmp/lib");
        assert!(safe_join(dir, "audio/a.mp3").is_some());
        assert!(safe_join(dir, "../secret.mp3").is_none());
        assert!(safe_join(dir, "/etc/passwd").is_none());
        assert!(safe_join(dir, "audio/../../x.mp3").is_none());
    }

    #[test]
    fn scan_and_delete_roundtrip() {
        let dir = temp_dir("scan");
        ensure_dirs(&dir).unwrap();
        std::fs::write(audio_dir(&dir).join("my_song.mp3"), b"not really mp3").unwrap();
        let mut idx = LibraryIndex::default();
        let added = scan_dir(&dir, &mut idx);
        assert_eq!(added, 1);
        assert_eq!(idx.tracks.len(), 1);
        let t = &idx.tracks[0];
        assert_eq!(t.id, "my_song");
        assert_eq!(t.title, "my song");
        assert_eq!(t.source, "import");
        // Повторное сканирование ничего не добавляет.
        assert_eq!(scan_dir(&dir, &mut idx), 0);
        // Удаление убирает и запись, и файл.
        assert!(delete_track(&dir, &mut idx, "my_song"));
        assert!(idx.tracks.is_empty());
        assert!(!audio_dir(&dir).join("my_song.mp3").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_survives_roundtrip() {
        let dir = temp_dir("index");
        ensure_dirs(&dir).unwrap();
        let mut idx = LibraryIndex::default();
        idx.tracks.push(Track {
            id: "abc".into(),
            title: "T".into(),
            author: "A".into(),
            album: String::new(),
            duration: 12,
            file: "audio/abc.m4a".into(),
            cover: None,
            added_at: 1,
            source: "youtube".into(),
        });
        std::fs::write(dir.join("audio/abc.m4a"), b"x").unwrap();
        save_index(&dir, &idx).unwrap();
        let back = load_index(&dir);
        assert_eq!(back.tracks.len(), 1);
        assert_eq!(back.tracks[0].id, "abc");
        // Мёртвая запись (файла нет) вычищается при загрузке.
        std::fs::remove_file(dir.join("audio/abc.m4a")).unwrap();
        assert!(load_index(&dir).tracks.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}