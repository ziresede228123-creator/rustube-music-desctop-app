//use strict settings — без фреймворков и без сборки: голый JS + Tauri invoke.
(function () {
  var invoke = function (cmd, args) { return window.__TAURI__.core.invoke(cmd, args || {}); };
  var current = null;
  var statusEl = document.getElementById('status');

  function setStatus(text, isErr) {
    statusEl.textContent = text || '';
    statusEl.className = isErr ? 'err' : '';
  }
  function getPath(obj, path) {
    return path.split('.').reduce(function (acc, k) { return acc == null ? undefined : acc[k]; }, obj);
  }
  function setPath(obj, path, value) {
    var keys = path.split('.');
    var target = obj;
    for (var i = 0; i < keys.length - 1; i++) target = target[keys[i]];
    target[keys[keys.length - 1]] = value;
  }
  function fields() { return Array.prototype.slice.call(document.querySelectorAll('[data-path]')); }

  function fill(cfg) {
    fields().forEach(function (el) {
      var v = getPath(cfg, el.getAttribute('data-path'));
      if (el.type === 'checkbox') el.checked = !!v;
      else el.value = v == null ? '' : v;
    });
    var tokens = (cfg.integrations && cfg.integrations.companionServerAuthTokens) || [];
    document.getElementById('tokens').value = Array.isArray(tokens) ? tokens.join('\n') : String(tokens || '');
  }

  function collect() {
    var cfg = JSON.parse(JSON.stringify(current));
    fields().forEach(function (el) {
      var path = el.getAttribute('data-path');
      var value;
      if (el.type === 'checkbox') {
        value = el.checked;
      } else if (el.type === 'number') {
        value = Number(el.value) || 0;
      } else {
        value = el.value;
        // Необязательные путь/ID храним как null, а не пустую строку.
        if ((path === 'appearance.customCssPath' || path === 'integrations.discordClientId') && el.value.trim() === '') {
          value = null;
        }
      }
      setPath(cfg, path, value);
    });
    cfg.integrations.companionServerAuthTokens =
      document.getElementById('tokens').value.split('\n').map(function (s) { return s.trim(); }).filter(Boolean);
    return cfg;
  }

  function showFailedShortcuts() {
    invoke('get_failed_shortcuts').then(function (map) {
      var failed = Object.keys(map || {}).filter(function (k) { return !map[k]; });
      document.getElementById('shortcut-failures').textContent =
        failed.length ? ('Не зарегистрировались: ' + failed.join(', ')) : '';
    }).catch(function () {});
  }

  invoke('get_config').then(function (cfg) { current = cfg; fill(cfg); showFailedShortcuts(); })
    .catch(function (e) { setStatus('Ошибка загрузки конфига: ' + e, true); });

  document.getElementById('save').addEventListener('click', function () {
    var cfg = collect();
    invoke('save_config', { config: cfg }).then(function () {
      current = cfg;
      setStatus('Сохранено ✓');
      showFailedShortcuts();
    }).catch(function (e) { setStatus('Ошибка сохранения: ' + e, true); });
  });

  document.getElementById('reset').addEventListener('click', function () {
    if (!confirm('Сбросить все настройки к значениям по умолчанию?')) return;
    invoke('reset_config').then(function (cfg) { current = cfg; fill(cfg); setStatus('Сброшено ✓'); showFailedShortcuts(); })
      .catch(function (e) { setStatus('Ошибка: ' + e, true); });
  });

  document.getElementById('main-window').addEventListener('click', function () {
    invoke('show_main_window').catch(function (e) { setStatus(String(e), true); });
  });
  document.getElementById('miniplayer').addEventListener('click', function () {
    invoke('toggle_miniplayer').catch(function (e) { setStatus(String(e), true); });
  });
})();
