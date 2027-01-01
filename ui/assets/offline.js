// Офлайн-библиотека: список скачанных треков + встроенный плеер на <audio>.
// Работает без интернета: файлы раздаёт локальный медиа-сервер Rust-а
// (http://127.0.0.1:<порт>/track/<id>), состояние плеера уходит в Rust
// той же командой report_player_state, что и из онлайн-страницы, поэтому
// мини-плеер, трей, хоткеи и companion-server работают одинаково.
(function () {
  'use strict';

  var invoke = function (cmd, args) { return window.__TAURI__.core.invoke(cmd, args || {}); };

  var audio = document.getElementById('audio');
  var els = {
    list: document.getElementById('list'),
    empty: document.getElementById('empty'),
    connText: document.getElementById('conn-text'),
    connPill: document.getElementById('conn-pill'),
    btnCheck: document.getElementById('btn-check'),
    btnOnline: document.getElementById('btn-online'),
    btnImport: document.getElementById('btn-import'),
    btnImport2: document.getElementById('btn-import2'),
    btnRefresh: document.getElementById('btn-refresh'),
    btnFolder: document.getElementById('btn-folder'),
    pCover: document.getElementById('p-cover'),
    pTitle: document.getElementById('p-title'),
    pAuthor: document.getElementById('p-author'),
    pCur: document.getElementById('p-cur'),
    pDur: document.getElementById('p-dur'),
    pSeek: document.getElementById('p-seek'),
    pShuffle: document.getElementById('p-shuffle'),
    pPrev: document.getElementById('p-prev'),
    pPlay: document.getElementById('p-play'),
    pNext: document.getElementById('p-next'),
    pRepeat: document.getElementById('p-repeat'),
    pVol: document.getElementById('p-vol'),
    toast: document.getElementById('toast'),
  };

  var base = '';                 // http://127.0.0.1:<port>
  var library = { tracks: [] };  // LibraryIndex из Rust
  var currentId = null;
  var shuffle = false;
  var repeat = 'off';            // off | all | one
  var online = false;
  var pendingSeek = null;        // куда перемотать после loadedmetadata

  // --- localStorage ---------------------------------------------------------
  function lsGet(key) {
    try { return localStorage.getItem('rustube.offline.' + key); } catch (e) { return null; }
  }
  function lsSet(key, val) {
    try { localStorage.setItem('rustube.offline.' + key, String(val)); } catch (e) { /* приватный режим и т.п. */ }
  }

  // --- утилиты --------------------------------------------------------------
  function fmt(sec) {
    sec = Math.max(0, Math.floor(sec || 0));
    var m = Math.floor(sec / 60), s = sec % 60;
    return m + ':' + (s < 10 ? '0' : '') + s;
  }
  function trackById(id) {
    var tracks = library.tracks || [];
    for (var i = 0; i < tracks.length; i++) if (tracks[i].id === id) return tracks[i];
    return null;
  }
  function indexOfId(id) {
    var tracks = library.tracks || [];
    for (var i = 0; i < tracks.length; i++) if (tracks[i].id === id) return i;
    return -1;
  }
  function trackUrl(t) { return base + '/track/' + encodeURIComponent(t.id); }
  function coverUrl(t) { return (t.cover && base) ? base + '/cover/' + encodeURIComponent(t.id) : ''; }

  var toastTimer = null;
  function toast(msg, ok) {
    els.toast.textContent = msg;
    els.toast.hidden = false;
    els.toast.style.borderLeftColor = ok === false ? '#ff5252' : '#34d399';
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { els.toast.hidden = true; }, 6000);
  }

  // --- список треков --------------------------------------------------------
  function renderList() {
    var tracks = library.tracks || [];
    els.list.innerHTML = '';
    els.empty.hidden = tracks.length > 0;
    tracks.forEach(function (t, i) {
      var li = document.createElement('li');
      li.className = 'track' + (t.id === currentId ? ' active' : '');
      li.dataset.id = t.id;

      var idx = document.createElement('span');
      idx.className = 't-idx';
      idx.textContent = String(i + 1);

      var img = document.createElement('img');
      img.className = 't-cover';
      img.alt = '';
      var cu = coverUrl(t);
      if (cu) {
        img.src = cu;
        img.onerror = function () { img.style.visibility = 'hidden'; };
      } else {
        img.style.visibility = 'hidden';
      }

      var meta = document.createElement('div');
      meta.className = 't-meta';
      var title = document.createElement('div');
      title.className = 't-title';
      title.textContent = t.title || 'Без названия';
      var author = document.createElement('div');
      author.className = 't-author';
      author.textContent = t.author || '';
      meta.append(title, author);

      var dur = document.createElement('span');
      dur.className = 't-dur';
      dur.textContent = t.duration ? fmt(t.duration) : '';

      var del = document.createElement('button');
      del.className = 't-del';
      del.title = 'Удалить из библиотеки';
      del.textContent = '✕';
      del.addEventListener('click', function (ev) { ev.stopPropagation(); removeTrack(t); });

      li.append(idx, img, meta, dur, del);
      li.addEventListener('click', function () { playTrack(t.id, true); });
      els.list.appendChild(li);
    });
  }

  function updateMeta(t) {
    if (!t) {
      els.pTitle.textContent = 'Ничего не выбрано';
      els.pAuthor.textContent = 'Выберите трек из списка';
      els.pCover.removeAttribute('src');
      els.pDur.textContent = '0:00';
      return;
    }
    els.pTitle.textContent = t.title || 'Без названия';
    els.pAuthor.textContent = t.author || '';
    var cu = coverUrl(t);
    if (cu) {
      els.pCover.onerror = function () { els.pCover.removeAttribute('src'); };
      els.pCover.src = cu;
    } else {
      els.pCover.removeAttribute('src');
    }
    var d = (isFinite(audio.duration) && audio.duration > 0) ? audio.duration : (t.duration || 0);
    els.pDur.textContent = fmt(d);
  }

  // --- управление воспроизведением -----------------------------------------
  function playTrack(id, autoplay) {
    var t = trackById(id);
    if (!t) return;
    var changed = currentId !== id;
    currentId = id;
    lsSet('lastTrackId', id);
    if (changed) lsSet('pos', 0);
    audio.src = trackUrl(t);
    audio.load();
    updateMeta(t);
    renderList();
    if (autoplay) {
      var p = audio.play();
      if (p && p.catch) p.catch(function () {});
    }
    report();
  }

  function togglePlay() {
    if (!currentId) {
      var tracks = library.tracks || [];
      if (tracks.length) playTrack(tracks[0].id, true);
      return;
    }
    if (audio.paused) {
      var p = audio.play();
      if (p && p.catch) p.catch(function () {});
    } else {
      audio.pause();
    }
  }

  function nextTrack(autoplay) {
    var tracks = library.tracks || [];
    if (!tracks.length) return;
    var i = indexOfId(currentId);
    var n;
    if (shuffle && tracks.length > 1) {
      do { n = Math.floor(Math.random() * tracks.length); } while (n === i);
    } else {
      n = i + 1;
      if (n >= tracks.length) {
        if (repeat === 'all' || !autoplay) n = 0;
        else { audio.pause(); return; } // конец списка, повтор выключен
      }
      if (n < 0) n = 0;
    }
    playTrack(tracks[n].id, autoplay);
  }

  function prevTrack() {
    var tracks = library.tracks || [];
    if (!tracks.length) return;
    if (audio.currentTime > 3) { audio.currentTime = 0; return; }
    var i = indexOfId(currentId);
    var n = i - 1;
    if (n < 0) n = tracks.length - 1;
    playTrack(tracks[n].id, true);
  }

  function cycleRepeat() {
    repeat = repeat === 'off' ? 'all' : (repeat === 'all' ? 'one' : 'off');
    lsSet('repeat', repeat);
    updateToggles();
  }

  function updateToggles() {
    els.pShuffle.classList.toggle('on', !!shuffle);
    els.pRepeat.classList.toggle('on', repeat !== 'off');
    els.pRepeat.title = 'Повтор: ' + (repeat === 'one' ? 'один трек' : (repeat === 'all' ? 'весь список' : 'выключен'));
  }

  function removeTrack(t) {
    if (!window.confirm('Удалить «' + (t.title || t.id) + '» из офлайн-библиотеки?')) return;
    invoke('delete_track', { id: t.id }).then(function () {
      if (currentId === t.id) {
        audio.pause();
        audio.removeAttribute('src');
        currentId = null;
        updateMeta(null);
      }
      return reloadLibrary();
    }).catch(function (e) { toast('Не удалось удалить: ' + e, false); });
  }

  function reloadLibrary() {
    return invoke('get_library').then(function (lib) {
      library = lib || { tracks: [] };
      if (currentId && !trackById(currentId)) {
        audio.pause();
        audio.removeAttribute('src');
        currentId = null;
        updateMeta(null);
      }
      renderList();
      if (currentId) updateMeta(trackById(currentId));
    }).catch(function (e) { toast('Не удалось обновить библиотеку: ' + e, false); });
  }

  // --- состояние плеера -> Rust (тот же формат, что у онлайн-хука) ---------
  function report() {
    var t = trackById(currentId);
    var dur = (isFinite(audio.duration) && audio.duration > 0) ? audio.duration : (t ? (t.duration || 0) : 0);
    var trackState = 'unknown';
    if (t) trackState = audio.paused ? 'paused' : (audio.readyState >= 3 ? 'playing' : 'buffering');
    var payload = {
      payload: {
        videoDetails: t ? {
          id: t.id,
          title: t.title || '',
          author: t.author || '',
          channelId: '',
          durationSeconds: Math.round(dur),
          thumbnails: coverUrl(t) ? [{ url: coverUrl(t), width: 300, height: 300 }] : [],
          album: t.album || null,
          albumId: null,
          videoType: 'music_audio',
          likeStatus: 'indifferent',
          isLive: false,
        } : null,
        playlistId: null,
        trackState: trackState,
        queue: null,
        videoProgress: audio.currentTime || 0,
        volume: Math.round((audio.muted ? 0 : audio.volume) * 100),
        muted: !!audio.muted,
        adPlaying: false,
        hasFullMetadata: !!t,
        shuffleEnabled: !!shuffle,
        repeatMode: repeat === 'one' ? 'one' : (repeat === 'all' ? 'all' : 'none'),
      },
    };
    invoke('report_player_state', payload).catch(function () {});
  }

  // --- команды из Rust (хоткеи, трей, мини-плеер, companion) ---------------
  window.__offlineCommand = function (name, data) {
    try {
      switch (name) {
        case 'play': {
          var p = audio.play(); if (p && p.catch) p.catch(function () {});
          break;
        }
        case 'pause': audio.pause(); break;
        case 'playPause': togglePlay(); break;
        case 'next': nextTrack(true); break;
        case 'previous': prevTrack(); break;
        case 'setVolume': {
          var v = Number(data);
          if (isFinite(v)) { audio.volume = Math.min(1, Math.max(0, v / 100)); audio.muted = false; }
          break;
        }
        case 'volumeUp': audio.volume = Math.min(1, audio.volume + 0.1); audio.muted = false; break;
        case 'volumeDown': audio.volume = Math.max(0, audio.volume - 0.1); break;
        case 'mute': audio.muted = true; break;
        case 'unmute': audio.muted = false; break;
        case 'toggleMute': audio.muted = !audio.muted; break;
        case 'seekTo': {
          var s = Number(data);
          if (isFinite(s) && s >= 0) audio.currentTime = s;
          break;
        }
        case 'shuffle': shuffle = !shuffle; lsSet('shuffle', shuffle ? '1' : '0'); updateToggles(); break;
        case 'cycleRepeatMode':
        case 'repeatMode': cycleRepeat(); break;
        case 'changeVideo':
        case 'navigate': {
          var id = data && (data.videoId || data.video_id || data.id);
          if (id && trackById(String(id))) playTrack(String(id), true);
          break;
        }
        case 'playQueueIndex': {
          var tracks = library.tracks || [];
          var i = Number(data);
          if (isFinite(i) && tracks[i]) playTrack(tracks[i].id, true);
          break;
        }
        case 'toggleLike':
        case 'toggleDislike':
        case 'queueAdd':
        case 'queueRemove':
        case 'queueMove':
          break; // в офлайн-режиме нечего лайкать/ставить в очередь
        default: break;
      }
    } catch (e) { /* команды не должны ломать плеер */ }
  };

  // --- события <audio> ------------------------------------------------------
  audio.addEventListener('play', function () { els.pPlay.textContent = '⏸'; savePos(); report(); });
  audio.addEventListener('pause', function () { els.pPlay.textContent = '▶'; savePos(); report(); });
  audio.addEventListener('ended', function () {
    if (repeat === 'one') { audio.currentTime = 0; var p = audio.play(); if (p && p.catch) p.catch(function () {}); return; }
    nextTrack(true);
  });
  audio.addEventListener('loadedmetadata', function () {
    if (pendingSeek != null && isFinite(audio.duration)) {
      try { audio.currentTime = Math.min(pendingSeek, Math.max(0, audio.duration - 1)); } catch (e) {}
      pendingSeek = null;
    }
    updateMeta(trackById(currentId));
    report();
  });
  audio.addEventListener('timeupdate', function () {
    if (isFinite(audio.duration) && audio.duration > 0) {
      els.pSeek.value = String(Math.round((audio.currentTime / audio.duration) * 1000));
    }
    els.pCur.textContent = fmt(audio.currentTime);
  });
  audio.addEventListener('volumechange', function () {
    els.pVol.value = String(Math.round((audio.muted ? 0 : audio.volume) * 100));
    report();
  });
  audio.addEventListener('error', function () {
    if (currentId) toast('Не удалось открыть файл трека', false);
  });

  function savePos() {
    if (currentId && isFinite(audio.currentTime)) lsSet('pos', audio.currentTime);
  }
  setInterval(function () { if (!audio.paused) savePos(); }, 5000);
  setInterval(report, 1000);

  // --- кнопки ---------------------------------------------------------------
  els.pPlay.addEventListener('click', togglePlay);
  els.pNext.addEventListener('click', function () { nextTrack(true); });
  els.pPrev.addEventListener('click', prevTrack);
  els.pShuffle.addEventListener('click', function () {
    shuffle = !shuffle; lsSet('shuffle', shuffle ? '1' : '0'); updateToggles(); report();
  });
  els.pRepeat.addEventListener('click', function () { cycleRepeat(); report(); });
  els.pSeek.addEventListener('input', function () {
    if (isFinite(audio.duration) && audio.duration > 0) {
      audio.currentTime = (Number(els.pSeek.value) / 1000) * audio.duration;
    }
  });
  els.pVol.addEventListener('input', function () {
    audio.muted = false;
    audio.volume = Math.min(1, Math.max(0, Number(els.pVol.value) / 100));
    lsSet('vol', els.pVol.value);
  });

  function checkOnline() {
    els.btnCheck.disabled = true;
    invoke('open_online').then(function (ok) {
      if (!ok) toast('YouTube Music пока недоступен — остаёмся в офлайн-режиме', false);
    }).catch(function (e) {
      toast('Проверка не удалась: ' + e, false);
    }).then(function () { els.btnCheck.disabled = false; });
  }
  els.btnCheck.addEventListener('click', checkOnline);
  els.btnOnline.addEventListener('click', checkOnline);

  function importFiles() {
    invoke('import_audio_files').then(function (lib) {
      if (lib) { library = lib; renderList(); }
      toast('Импорт завершён', true);
    }).catch(function (e) { toast('Импорт: ' + e, false); });
  }
  els.btnImport.addEventListener('click', importFiles);
  els.btnImport2.addEventListener('click', importFiles);

  els.btnRefresh.addEventListener('click', function () {
    invoke('refresh_library').then(function (lib) {
      if (lib) { library = lib; renderList(); }
      toast('Библиотека обновлена', true);
    }).catch(function (e) { toast('Обновление: ' + e, false); });
  });

  els.btnFolder.addEventListener('click', function () {
    invoke('open_library_folder').catch(function (e) { toast('Не удалось открыть папку: ' + e, false); });
  });

  // Пробел — play/pause (если фокус не в поле ввода).
  document.addEventListener('keydown', function (ev) {
    if (ev.code !== 'Space') return;
    var tag = (ev.target && ev.target.tagName || '').toLowerCase();
    if (tag === 'input' || tag === 'textarea' || tag === 'button') return;
    ev.preventDefault();
    togglePlay();
  });

  // --- сеть -----------------------------------------------------------------
  function setOnline(v) {
    online = !!v;
    if (online) {
      els.connPill.textContent = '● YouTube Music доступен';
      els.connPill.className = 'pill ok';
      els.connText.textContent = 'Соединение есть — можно вернуться в онлайн-версию.';
      els.btnOnline.disabled = false;
    } else {
      els.connPill.textContent = '● Нет соединения — офлайн';
      els.connPill.className = 'pill off';
      els.connText.textContent = 'YouTube Music недоступен — играет офлайн-библиотека.';
      els.btnOnline.disabled = true;
    }
  }

  // --- старт ----------------------------------------------------------------
  function restoreLast() {
    var id = lsGet('lastTrackId');
    if (!id) return;
    var t = trackById(id);
    if (!t) return;
    var pos = Number(lsGet('pos'));
    if (isFinite(pos) && pos > 0) pendingSeek = pos;
    playTrack(id, false);
  }

  function boot() {
    var vol = lsGet('vol');
    if (vol !== null && isFinite(Number(vol))) {
      audio.volume = Math.min(1, Math.max(0, Number(vol) / 100));
    }
    els.pVol.value = String(Math.round(audio.volume * 100));
    shuffle = lsGet('shuffle') === '1';
    var r = lsGet('repeat');
    repeat = (r === 'all' || r === 'one') ? r : 'off';
    updateToggles();

    invoke('get_media_base').then(function (b) {
      base = b || '';
      return invoke('get_library');
    }).then(function (lib) {
      library = lib || { tracks: [] };
      renderList();
      restoreLast();
    }).catch(function (e) {
      toast('Ошибка загрузки библиотеки: ' + e, false);
    });

    invoke('get_online_status').then(function (v) { setOnline(!!v); }).catch(function () {});

    if (window.__TAURI__ && window.__TAURI__.event) {
      window.__TAURI__.event.listen('library-changed', function () { reloadLibrary(); }).catch(function () {});
      window.__TAURI__.event.listen('connectivity-changed', function (e) {
        setOnline(!!(e.payload && e.payload.online));
      }).catch(function () {});
    }
  }

  boot();
})();