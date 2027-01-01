//! JavaScript, который встраивается в страницу YouTube Music.
//!
//! Это упрощённый порт `src/renderer/ytmview/scripts/` из оригинала:
//! в Electron инжект ходил в Redux-стор YTM через ProtectedAPI/MessagePort,
//! здесь — публичный player API (`#movie_player`) + события `<video>` +
//! редкие опросы DOM. Никакого доступа к внутреннему стору YTM не нужно,
//! поэтому скрипт короче и не ломается при мелких изменениях стора.
//!
//! Два пути задач:
//! 1. [`HOOK_JS`] — initialization script главного окна: шлёт состояние
//!    плеера в Rust командой `report_player_state` (доступна удалённой
//!    странице только благодаря remote-capability, см. README §Безопасность).
//! 2. [`execute_js`] — собирает JS для команд управления (play/next/...),
//!    Rust выполняет его через `webview.eval()`.

/// Скрипт-хук, встраиваемый при загрузке главного окна.
pub const HOOK_JS: &str = r#"
(() => {
  if (location.hostname !== 'music.youtube.com') return;
  if (window.__rustubeHookInstalled) return;
  window.__rustubeHookInstalled = true;

  const invoke = (cmd, args) => {
    try {
      const core = window.__TAURI__ && window.__TAURI__.core;
      if (core && typeof core.invoke === 'function') {
        const p = core.invoke(cmd, args);
        if (p && typeof p.catch === 'function') p.catch(() => {});
      }
    } catch (e) { /* страница ещё не готова — молча */ }
  };

  const playerApi = () => document.getElementById('movie_player');
  const videoEl = () => document.querySelector('video');

  const stateName = (n) => ({ '-1': 'unknown', '0': 'paused', '1': 'playing',
                              '2': 'buffering', '3': 'buffering', '5': 'buffering' })[String(n)] || 'unknown';

  function likeStatus() {
    try {
      const btn = document.querySelector(
        'ytmusic-like-button-renderer button, #like-button-renderer button, .like-button button');
      const label = ((btn && (btn.getAttribute('aria-label') || '')) + ' ' +
                     (btn && btn.getAttribute('aria-pressed') === 'true' ? 'pressed ' : ''));
      if (/unlike|liked|нравится|лайк/i.test(label) && !/^like/i.test(label.trim())) return 'like';
      if (btn && btn.getAttribute('aria-pressed') === 'true') return 'like';
      // У кнопки дизлайка аналогично:
      const dis = document.querySelector(
        'ytmusic-dislike-button-renderer button, #dislike-button-renderer button, .dislike-button button');
      if (dis && dis.getAttribute('aria-pressed') === 'true') return 'dislike';
      return 'indifferent';
    } catch (e) { return 'unknown'; }
  }

  function shuffleEnabled() {
    try {
      const b = document.querySelector('.shuffle-button, ytmusic-player-bar .shuffle');
      if (!b) return false;
      return b.getAttribute('aria-pressed') === 'true' ||
             /shuffle.*on|перемеш/i.test(b.getAttribute('aria-label') || '');
    } catch (e) { return false; }
  }

  function repeatMode() {
    try {
      const b = document.querySelector('.repeat-button, ytmusic-player-bar .repeat');
      if (!b) return 'unknown';
      const pressed = b.getAttribute('aria-pressed') === 'true';
      const label = (b.getAttribute('aria-label') || b.title || '').toLowerCase();
      if (/repeat one|повтор.*один|repeat.*1/.test(label)) return 'one';
      if (pressed || /repeat|повтор/.test(label)) return 'all';
      return 'none';
    } catch (e) { return 'unknown'; }
  }

  function collect() {
    try {
      const p = playerApi();
      if (!p || typeof p.getPlayerResponse !== 'function') return;
      const resp = p.getPlayerResponse() || {};
      const vd = resp.videoDetails || {};
      if (!vd.videoId) return;

      let progress = 0, volume = 100, muted = false, playerState = -1;
      try { progress = typeof p.getCurrentTime === 'function' ? p.getCurrentTime() : (videoEl()?.currentTime || 0); } catch (e) {}
      try { volume = typeof p.getVolume === 'function' ? p.getVolume() : 100; } catch (e) {}
      try { muted = typeof p.isMuted === 'function' ? p.isMuted() : false; } catch (e) {}
      try { playerState = typeof p.getPlayerState === 'function' ? p.getPlayerState() : -1; } catch (e) {}
      let playlistId = null;
      try { playlistId = typeof p.getPlaylistId === 'function' ? (p.getPlaylistId() || null) : null; } catch (e) {}

      const thumbs = (vd.thumbnail && vd.thumbnail.thumbnails) || [];
      // Запоминаем текущий трек для кнопки «Скачать».
      window.__rustubeCurrent = {
        videoId: vd.videoId,
        title: vd.title || '',
        author: vd.author || '',
        durationSeconds: Number(vd.lengthSeconds || 0),
      };
      invoke('report_player_state', { payload: {
        videoDetails: {
          id: vd.videoId,
          title: vd.title || '',
          author: vd.author || '',
          channelId: vd.channelId || '',
          durationSeconds: Number(vd.lengthSeconds || 0),
          isLive: !!vd.isLive,
          album: null,
          albumId: null,
          videoType: 'music_audio',
          likeStatus: likeStatus(),
          thumbnails: thumbs.map(t => ({ url: t.url || '', width: t.width || 0, height: t.height || 0 })),
        },
        playlistId,
        trackState: stateName(playerState),
        queue: null,
        videoProgress: Number(progress) || 0,
        volume: Math.round(Number(volume) || 0),
        muted: !!muted,
        adPlaying: false,
        hasFullMetadata: true,
        shuffleEnabled: shuffleEnabled(),
        repeatMode: repeatMode(),
      }});
    } catch (e) { /* не падаем в страницу YTM */ }
  }

  function toast(msg, ok) {
    try {
      let el = document.getElementById('rustube-toast');
      if (!el) {
        el = document.createElement('div');
        el.id = 'rustube-toast';
        el.style.cssText = 'position:fixed;left:50%;bottom:96px;transform:translateX(-50%);z-index:99999;' +
          'max-width:70%;padding:10px 16px;border-radius:10px;background:rgba(20,20,20,.94);color:#fff;' +
          'font:13px/1.45 system-ui,sans-serif;box-shadow:0 6px 22px rgba(0,0,0,.45);display:none';
        document.body.appendChild(el);
      }
      el.textContent = msg;
      el.style.borderLeft = ok === false ? '4px solid #ff5252' : '4px solid #34d399';
      el.style.display = 'block';
      clearTimeout(el.__rustubeTimer);
      el.__rustubeTimer = setTimeout(() => { el.style.display = 'none'; }, 6000);
    } catch (e) {}
  }

  function installDownloadButton() {
    // Кнопка «Скачать в офлайн-библиотеку». Скачивание бесплатное:
    // никаких подписок и пейволла — Rust сам сохранит трек в библиотеку.
    try {
      if (document.getElementById('rustube-dl')) return;
      const btn = document.createElement('button');
      btn.id = 'rustube-dl';
      btn.title = 'Скачать трек в офлайн-библиотеку';
      btn.textContent = '\u2B07';
      btn.onclick = () => {
        const cur = window.__rustubeCurrent;
        if (!cur || !cur.videoId) { toast('Сначала включите трек в плеере', false); return; }
        if (btn.dataset.busy) return;
        btn.dataset.busy = '1';
        btn.textContent = '\u2026';
        const done = (msg, ok) => { btn.dataset.busy = ''; btn.textContent = '\u2B07'; toast(msg, ok); };
        try {
          const core = window.__TAURI__ && window.__TAURI__.core;
          if (!core || typeof core.invoke !== 'function') { done('Tauri IPC недоступен', false); return; }
          Promise.resolve(core.invoke('download_current_track', {
            videoId: cur.videoId,
            title: cur.title || '',
            author: cur.author || '',
            durationSeconds: cur.durationSeconds || 0,
          })).then((t) => {
            done('Сохранено в офлайн-библиотеку: ' + ((t && t.title) ? t.title : cur.title), true);
          }).catch((e) => done('Не удалось скачать: ' + e, false));
        } catch (e) { done('Ошибка: ' + e, false); }
      };
      document.body.appendChild(btn);
    } catch (e) {}
  }

  function installExtras() {
    try {
      if (!document.getElementById('rustube-nav')) {
        // Стрелки навигации назад/вперёд, как в оригинале (createNavigationMenuArrows).
        const style = document.createElement('style');
        style.textContent =
          '#rustube-nav{position:fixed;top:12px;left:12px;z-index:9999;display:flex;gap:4px}' +
          '#rustube-nav button{width:32px;height:32px;border-radius:50%;border:0;' +
          'background:rgba(20,20,20,.75);color:#fff;font-size:18px;cursor:pointer}' +
          '#rustube-nav button:disabled{opacity:.3;cursor:default}' +
          '#rustube-dl{position:fixed;top:12px;right:12px;z-index:9999;width:36px;height:36px;' +
          'border-radius:50%;border:0;background:rgba(20,20,20,.75);color:#fff;font-size:18px;cursor:pointer}';
        document.documentElement.appendChild(style);
        const wrap = document.createElement('div');
        wrap.id = 'rustube-nav';
        const back = document.createElement('button'); back.textContent = '\u2190'; back.title = 'Назад';
        const fwd = document.createElement('button'); fwd.textContent = '\u2192'; fwd.title = 'Вперёд';
        back.onclick = () => history.back();
        fwd.onclick = () => history.forward();
        const sync = () => { back.disabled = history.length <= 1; };
        sync();
        window.addEventListener('popstate', sync);
        wrap.append(back, fwd);
        document.body.appendChild(wrap);
      }
      installDownloadButton();
    } catch (e) {}
  }

  function start() {
    const p = playerApi();
    if (!p) return false;
    try { p.addEventListener('onStateChange', collect); } catch (e) {}
    try { p.addEventListener('onVideoDataChange', collect); } catch (e) {}
    const v = videoEl();
    if (v) { v.addEventListener('play', collect); v.addEventListener('pause', collect); }
    collect();
    installExtras();
    setInterval(collect, 1000);
    setInterval(installExtras, 3000);
    return true;
  }

  const timer = setInterval(() => { if (start()) clearInterval(timer); }, 250);
  setTimeout(() => clearInterval(timer), 30000);
})();
"#;

/// Команды, которые понимают companion-server и хоткеи (совместимы с API v1 оригинала).
pub const KNOWN_COMMANDS: &[&str] = &[
    "playPause",
    "play",
    "pause",
    "volumeUp",
    "volumeDown",
    "setVolume",
    "mute",
    "unmute",
    "toggleMute",
    "seekTo",
    "next",
    "previous",
    "repeatMode",
    "cycleRepeatMode",
    "shuffle",
    "playQueueIndex",
    "toggleLike",
    "toggleDislike",
    "queueAdd",
    "queueRemove",
    "queueMove",
    "changeVideo",
    "navigate",
];

/// Собирает JS для выполнения команды управления в главном окне.
///
/// `data` — опциональный аргумент команды (число для setVolume/seekTo,
/// объект для changeVideo/navigate), сериализуется через serde_json,
/// поэтому инъекции в JS-строку быть не может.
pub fn execute_js(command: &str, data: Option<serde_json::Value>) -> Result<String, String> {
    let body = match command {
        "play" => "P('playVideo')".to_string(),
        "pause" => "P('pauseVideo')".to_string(),
        "playPause" => "(()=>{const p=api();if(!p)return;p.getPlayerState&&p.getPlayerState()===1?p.pauseVideo():p.playVideo();})()".to_string(),
        "next" => "(()=>{const p=api();if(p&&p.nextVideo)p.nextVideo();else click('.next-button');})()".to_string(),
        "previous" => "(()=>{const p=api();if(p&&p.previousVideo)p.previousVideo();else click('.previous-button');})()".to_string(),
        "volumeUp" => "(()=>{const p=api();if(p&&p.getVolume&&p.setVolume)p.setVolume(Math.min(100,p.getVolume()+10));})()".to_string(),
        "volumeDown" => "(()=>{const p=api();if(p&&p.getVolume&&p.setVolume)p.setVolume(Math.max(0,p.getVolume()-10));})()".to_string(),
        "setVolume" => {
            let v = data.as_ref().and_then(|d| d.as_f64()).ok_or("setVolume: нужно число 0..100")?;
            if !(0.0..=100.0).contains(&v) {
                return Err("setVolume: значение должно быть 0..100".into());
            }
            format!("P('setVolume',{v})")
        }
        "mute" => "P('mute')".to_string(),
        "unmute" => "P('unMute')".to_string(),
        "toggleMute" => "(()=>{const p=api();if(!p)return;p.isMuted&&p.isMuted()?p.unMute():p.mute();})()".to_string(),
        "seekTo" => {
            let v = data.as_ref().and_then(|d| d.as_f64()).ok_or("seekTo: нужно число секунд")?;
            if v < 0.0 || !v.is_finite() {
                return Err("seekTo: отрицательное значение".into());
            }
            format!("P('seekTo',{v})")
        }
        "shuffle" => "click('.shuffle-button')".to_string(),
        "cycleRepeatMode" | "repeatMode" => "click('.repeat-button')".to_string(),
        "toggleLike" => "click('ytmusic-like-button-renderer button, #like-button-renderer button, .like-button button')".to_string(),
        "toggleDislike" => "click('ytmusic-dislike-button-renderer button, #dislike-button-renderer button, .dislike-button button')".to_string(),
        "playQueueIndex" => "click('.queue-panel .selected')".to_string(), // best-effort, см. roadmap
        "queueAdd" | "queueRemove" | "queueMove" => {
            return Err(format!("команда {command} пока не поддерживается (см. roadmap)"))
        }
        "changeVideo" | "navigate" => {
            // data: {"videoId": "...", "playlistId": "..."} — собираем URL на Rust-стороне.
            let video_id = data.as_ref().and_then(|d| d.get("videoId")).and_then(|v| v.as_str());
            let playlist_id = data.as_ref().and_then(|d| d.get("playlistId")).and_then(|v| v.as_str());
            let mut url = String::from("https://music.youtube.com/watch");
            let mut first = true;
            if let Some(id) = video_id.filter(|s| !s.is_empty()) {
                url.push_str(&format!("?v={id}"));
                first = false;
            }
            if let Some(id) = playlist_id.filter(|s| !s.is_empty()) {
                url.push_str(&format!("{}list={id}", if first { "?" } else { "&" }));
            }
            if first {
                return Err("changeVideo: нужен videoId или playlistId".into());
            }
            let url_js = serde_json::to_string(&url).map_err(|e| e.to_string())?;
            format!("location.href={url_js}")
        }
        other => return Err(format!("неизвестная команда: {other}")),
    };
    Ok(format!(
        "(()=>{{try{{const api=()=>document.getElementById('movie_player');\
         const P=(m,a)=>{{const p=api();if(p&&typeof p[m]==='function')p[m](a);}};\
         const click=(s)=>{{const el=document.querySelector(s);if(el)el.click();}};\
         {body}}}catch(e){{console.debug('[rustube]',e)}}}})();"
    ))
}

/// Команды, которые понимает офлайн-плеер (`ui/assets/offline.js`).
/// Список тот же, что у онлайн-режима, чтобы хоткеи, трей, мини-плеер и
/// companion-server работали одинаково в обоих режимах.
pub fn execute_offline_js(command: &str, data: Option<serde_json::Value>) -> Result<String, String> {
    if !KNOWN_COMMANDS.contains(&command) {
        return Err(format!("неизвестная команда: {command}"));
    }
    let name = serde_json::to_string(command).map_err(|e| e.to_string())?;
    let data = serde_json::to_string(&data.unwrap_or(serde_json::Value::Null))
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "(()=>{{try{{if(typeof window.__offlineCommand==='function')window.__offlineCommand({name},{data});}}catch(e){{console.debug('[rustube offline]',e)}}}})();"
    ))
}

/// JS для применения zoom и пользовательского CSS в главном окне.
pub fn appearance_js(zoom_percent: u32, custom_css: Option<&str>) -> String {
    let zoom = (zoom_percent.clamp(25, 500)) as f64 / 100.0;
    let css_js = match custom_css {
        Some(css) => {
            let css_json = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".into());
            format!(
                "{{const old=document.getElementById('rustube-custom-css');if(old)old.remove();\
                 const s=document.createElement('style');s.id='rustube-custom-css';\
                 s.textContent={css_json};document.documentElement.appendChild(s);}}"
            )
        }
        None => "{const old=document.getElementById('rustube-custom-css');if(old)old.remove();}"
            .to_string(),
    };
    format!(
        "(() => {{try{{document.documentElement.style.zoom='{zoom}';{css_js}}}catch(e){{}}}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_play_js() {
        let js = execute_js("play", None).unwrap();
        assert!(js.contains("playVideo"));
        assert!(js.contains("movie_player"));
    }

    #[test]
    fn validates_volume() {
        assert!(execute_js("setVolume", Some(json!(50))).is_ok());
        assert!(execute_js("setVolume", Some(json!(101))).is_err());
        assert!(execute_js("setVolume", None).is_err());
    }

    #[test]
    fn change_video_url() {
        let js = execute_js(
            "changeVideo",
            Some(json!({"videoId": "abc", "playlistId": "PL1"})),
        )
        .unwrap();
        assert!(js.contains("watch?v=abc&list=PL1"));
        assert!(execute_js("changeVideo", Some(json!({}))).is_err());
    }

    #[test]
    fn unknown_command_rejected() {
        assert!(execute_js("rm_rf", None).is_err());
    }

    #[test]
    fn hook_mentions_main_entrypoints() {
        assert!(HOOK_JS.contains("report_player_state"));
        assert!(HOOK_JS.contains("music.youtube.com"));
        assert!(HOOK_JS.contains("movie_player"));
        // Ключ аргумента должен совпадать с параметром Rust-команды `payload`.
        assert!(HOOK_JS.contains("invoke('report_player_state', { payload:"));
        // Кнопка скачивания в офлайн-библиотеку.
        assert!(HOOK_JS.contains("download_current_track"));
    }

    #[test]
    fn offline_command_js() {
        let js = execute_offline_js("next", None).unwrap();
        assert!(js.contains("__offlineCommand"));
        assert!(js.contains("\"next\""));
        let js = execute_offline_js("setVolume", Some(json!(40))).unwrap();
        assert!(js.contains("40"));
        assert!(execute_offline_js("rm_rf", None).is_err());
    }
}
