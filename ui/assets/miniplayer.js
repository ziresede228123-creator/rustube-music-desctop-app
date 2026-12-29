(function () {
  var invoke = function (cmd, args) { return window.__TAURI__.core.invoke(cmd, args || {}); };
  var titleEl = document.getElementById('title');
  var authorEl = document.getElementById('author');
  var coverEl = document.getElementById('cover');
  var progressEl = document.getElementById('progress');
  var playPauseEl = document.getElementById('playpause');

  function render(state) {
    if (!state) return;
    var v = state.videoDetails;
    if (v) {
      titleEl.textContent = v.title || 'Без названия';
      authorEl.textContent = v.author || '';
      var thumb = (v.thumbnails || [])[v.thumbnails.length - 1];
      if (thumb && thumb.url) coverEl.src = thumb.url;
      var pct = v.durationSeconds > 0 ? Math.min(100, (state.videoProgress / v.durationSeconds) * 100) : 0;
      progressEl.style.width = pct + '%';
    } else {
      titleEl.textContent = 'Ничего не играет';
      authorEl.textContent = 'Откройте трек в главном окне';
      progressEl.style.width = '0%';
    }
    playPauseEl.textContent = state.trackState === 'playing' ? '⏸' : '▶';
  }

  invoke('get_player_state').then(render).catch(function () {});
  if (window.__TAURI__ && window.__TAURI__.event) {
    window.__TAURI__.event.listen('player-state-changed', function (e) { render(e.payload); }).catch(function () {});
  }

  document.querySelectorAll('[data-cmd]').forEach(function (btn) {
    btn.addEventListener('click', function () {
      invoke('player_execute', { command: btn.getAttribute('data-cmd') }).catch(function () {});
    });
  });
})();
