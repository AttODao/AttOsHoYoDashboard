// HoYoverse login, CAPTCHA step: loads the official Geetest widget (v3 or v4, as the server
// reported) and shows it in Geetest's own popup ("bind"), the way genshin.py's captcha page
// does. AHD never solves the check: the user does, and only the widget's result goes back
// to the AHD server. The web build loads this file from its own origin and listens for the
// `ahd-captcha` event (no eval under the CSP); the app evaluates it and reads the same
// events through `window.__ahdCaptchaSink`. Nothing here reads or stores the password.
(function () {
  'use strict';
  if (window.ahdCaptcha) {
    return;
  }
  // The only scripts and API servers this file loads; the web CSP allows exactly these.
  var SCRIPTS = {
    3: 'https://static.geetest.com/static/js/gt.0.5.0.js',
    4: 'https://static.geetest.com/v4/gt4.js'
  };
  var SERVERS = {3: ['api-na.geetest.com'], 4: ['gcaptcha4.captchami.com']};
  var loading = {};
  var current = null;

  function emit(token, kind, extra) {
    var detail = {token: token, kind: kind};
    if (extra) {
      for (var key in extra) {
        if (Object.prototype.hasOwnProperty.call(extra, key)) {
          detail[key] = extra[key];
        }
      }
    }
    var sinks = window.__ahdCaptchaSinks;
    if (sinks && typeof sinks[token] === 'function') {
      sinks[token](detail);
    }
    document.dispatchEvent(new CustomEvent('ahd-captcha', {detail: detail}));
  }

  function load(version) {
    if (!loading[version]) {
      loading[version] = new Promise(function (resolve, reject) {
        var script = document.createElement('script');
        script.src = SCRIPTS[version];
        script.async = true;
        script.referrerPolicy = 'no-referrer';
        script.onload = function () { resolve(); };
        script.onerror = function () {
          delete loading[version];
          script.remove();
          reject(new Error('load'));
        };
        document.head.appendChild(script);
      });
    }
    return loading[version];
  }

  // Stops the widget started with `token` (a newer widget is left alone: a replaced step
  // stops after its successor started).
  function stop(token) {
    if (!current || current.token !== token) {
      return;
    }
    var widget = current.widget;
    current = null;
    var meta = document.querySelector('meta[name="referrer"][data-ahd-captcha]');
    if (meta) {
      meta.remove();
    }
    if (widget && typeof widget.destroy === 'function') {
      try { widget.destroy(); } catch (ignored) { /* the widget is gone already */ }
    }
  }

  function show(entry) {
    if (!entry || !entry.widget) {
      return;
    }
    if (entry.version === 3) {
      entry.widget.verify();
    } else {
      entry.widget.showCaptcha();
    }
  }

  // Like genshin.py's captcha page, Geetest's requests leave without a Referer: the page
  // that shows the check is no business of Geetest's.
  // (Only while a widget is shown; removed again by stop.)
  function noReferrer() {
    if (!document.querySelector('meta[name="referrer"]')) {
      var meta = document.createElement('meta');
      meta.name = 'referrer';
      meta.content = 'no-referrer';
      meta.setAttribute('data-ahd-captcha', '');
      document.head.appendChild(meta);
    }
  }

  function start(spec) {
    if (current) {
      stop(current.token);
    }
    noReferrer();
    var version = spec.version === 3 ? 3 : 4;
    var token = spec.token;
    var entry = {token: token, version: version, widget: null};
    current = entry;
    if (SERVERS[version].indexOf(spec.api_server) < 0) {
      emit(token, 'load_failed');
      return;
    }
    load(version).then(function () {
      if (current !== entry) {
        return;
      }
      var init = version === 3 ? window.initGeetest : window.initGeetest4;
      if (typeof init !== 'function') {
        emit(token, 'load_failed');
        return;
      }
      var params = version === 3 ? {
        gt: spec.gt,
        challenge: spec.challenge,
        new_captcha: spec.new_captcha !== false,
        api_server: spec.api_server,
        https: true,
        product: 'bind',
        lang: spec.lang
      } : {
        captchaId: spec.captcha_id,
        riskType: spec.risk_type || undefined,
        userInfo: spec.user_info || JSON.stringify({session_id: spec.session_id}),
        apiServers: [spec.api_server],
        product: 'bind',
        language: spec.lang === 'ja' ? 'jpn' : 'eng'
      };
      init(params, function (widget) {
        if (current !== entry) {
          if (typeof widget.destroy === 'function') { widget.destroy(); }
          return;
        }
        entry.widget = widget;
        widget.onReady(function () {
          if (current === entry) {
            emit(token, 'ready');
            show(entry);
          }
        });
        widget.onSuccess(function () {
          if (current !== entry) {
            return;
          }
          var result = widget.getValidate();
          if (!result) {
            emit(token, 'failed');
            return;
          }
          var picked = {};
          var names = version === 3
            ? ['geetest_challenge', 'geetest_validate', 'geetest_seccode']
            : ['lot_number', 'pass_token', 'gen_time', 'captcha_output', 'captcha_id'];
          for (var i = 0; i < names.length; i++) {
            if (typeof result[names[i]] === 'string') {
              picked[names[i]] = result[names[i]];
            }
          }
          if (version === 4 && !picked.captcha_id) {
            picked.captcha_id = spec.captcha_id;
          }
          emit(token, 'solved', {result: picked});
        });
        widget.onError(function () {
          if (current === entry) {
            emit(token, 'failed');
          }
        });
        if (typeof widget.onClose === 'function') {
          widget.onClose(function () {
            if (current === entry) {
              emit(token, 'closed');
            }
          });
        }
      });
    }, function () {
      if (current === entry) {
        emit(token, 'load_failed');
      }
    });
  }

  // Closes Geetest's popup through its own close control (the app's Back key); false when
  // no popup is open.
  function close() {
    var controls = document.querySelectorAll('.geetest_close, .geetest_panel_close');
    for (var i = 0; i < controls.length; i++) {
      if (controls[i].offsetWidth || controls[i].offsetHeight) {
        controls[i].click();
        return true;
      }
    }
    return false;
  }

  window.ahdCaptcha = {
    start: start,
    open: function () { show(current); },
    close: close,
    stop: stop
  };
  // The web build asks for a start before this file has loaded.
  var pending = window.__ahdCaptchaPending;
  if (pending) {
    window.__ahdCaptchaPending = null;
    start(pending);
  }
})();
