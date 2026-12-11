(() => {
  // ---- Ads: removed from the player's data before YouTube's scripts read it, as Brave and
  // uBlock do on YouTube. adsPruned counts the responses that had any (reported per song).
  const KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams'];
  let adsPruned = 0;
  const prune = (o) => {
    if (o && typeof o === 'object') {
      let had = false;
      for (const k of KEYS) if (k in o) { delete o[k]; had = true; }
      if (had) adsPruned++;
      if (o.playerResponse && typeof o.playerResponse === 'object') prune(o.playerResponse);
    }
    return o;
  };
  const parse = JSON.parse;
  JSON.parse = function (...a) { return prune(parse.apply(this, a)); };
  const json = Response.prototype.json;
  Response.prototype.json = function () { return json.call(this).then(prune); };
  let initial;
  Object.defineProperty(window, 'ytInitialPlayerResponse', {
    configurable: true, get: () => initial, set: (v) => { initial = prune(v); },
  });

  if (window.top !== window) return;
  const post = (o) => window.ipc.postMessage(JSON.stringify(o));

  // ---- Audio only: the song version where there is one; otherwise the lowest video
  // quality, hidden behind the cover. Remembered across restarts.
  const KEY = 'ytmw-audio-only';
  let audioOnly = localStorage.getItem(KEY) === '1';
  const player = () => document.querySelector('#movie_player');
  // The Song/Video toggle says its mode in attributes (is-audio-playback-mode-selected,
  // toggle-disabled). Turning audio only off goes back to the video only where this
  // switched it to the song.
  let switchedToSong = false;
  const avToggle = () => {
    const t = document.querySelector('ytmusic-av-toggle');
    return t && !t.hasAttribute('toggle-disabled') ? t : null;
  };
  const preferSong = () => {
    const t = avToggle();
    if (t && t.getAttribute('is-audio-playback-mode-selected') !== 'true') {
      t.querySelector('.song-button')?.click();
      switchedToSong = true;
    }
  };
  const backToVideo = () => {
    const t = avToggle();
    if (switchedToSong && t && t.getAttribute('is-video-playback-mode-selected') !== 'true') {
      t.querySelector('.video-button')?.click();
    }
    switchedToSong = false;
  };
  // ---- Video quality, picked in the player bar and remembered. Auto lets the player choose
  // up to 1080p: 4K (AV1 without a GPU) took 111% of a core and 575 MB, 1080p 5% and 271 MB.
  // A fixed level is a range of one; audio only pins 144p whatever is picked.
  const QKEY = 'ytmw-quality';
  const QUALITIES = [
    ['auto', 'Auto (máx. 1080p)'], ['hd2160', '4K (2160p)'], ['hd1440', '1440p'], ['hd1080', '1080p'],
    ['hd720', '720p'], ['large', '480p'], ['medium', '360p'], ['small', '240p'], ['tiny', '144p'],
  ];
  let quality = localStorage.getItem(QKEY) || 'auto';
  if (!QUALITIES.some(([k]) => k === quality)) quality = 'auto';
  const setQuality = (p) => {
    if (!p?.setPlaybackQualityRange) return;
    if (audioOnly) p.setPlaybackQualityRange('tiny', 'tiny');
    else if (quality === 'auto') p.setPlaybackQualityRange('tiny', 'hd1080');
    else p.setPlaybackQualityRange(quality, quality);
  };
  const syncQualityPicker = () => {
    const sel = document.getElementById('ytmw-quality');
    if (!sel) return;
    sel.value = audioOnly ? 'tiny' : quality;
    sel.disabled = audioOnly;
    sel.title = audioOnly ? 'Calidad de video: 144p mientras Solo audio está activado' : 'Calidad de video';
  };

  const apply = (why) => {
    document.documentElement.classList.toggle('ytmw-audio-only', audioOnly);
    const p = player();
    setQuality(p);
    if (audioOnly) preferSong();
    else if (why === 'toggle') backToVideo();
    syncQualityPicker();
    const btn = document.getElementById('ytmw-audio-btn');
    if (btn) {
      btn.classList.toggle('on', audioOnly);
      btn.title = audioOnly ? 'Solo audio: activado (Ctrl+Shift+A)' : 'Solo audio: desactivado (Ctrl+Shift+A)';
    }
    // what the player settled on, once it had time to switch (buffered video plays first)
    if (why === 'toggle' || why === 'quality') setTimeout(() => {
      const v = document.querySelector('ytmusic-player video');
      post({ ev: 'quality', why, audioOnly, picked: quality, quality: player()?.getPlaybackQuality?.() || '',
             height: v?.videoHeight || 0, playing: v ? !v.paused : null });
    }, 6000);
  };
  const toggle = () => {
    audioOnly = !audioOnly;
    localStorage.setItem(KEY, audioOnly ? '1' : '0');
    apply('toggle');
  };
  // Hidden to the tray: audio only for as long as it's hidden, unless it already was.
  // Not saved, so the user's own choice is what the next start gets.
  let trayForced = false;
  const trayAudio = (on) => {
    if (on && !audioOnly) {
      audioOnly = trayForced = true;
      apply('toggle');
    } else if (!on && trayForced) {
      audioOnly = trayForced = false;
      apply('toggle');
    } else return;
    post({ ev: 'tray-audio', on });
  };
  const css = document.createElement('style');
  // Audio only: the video's column shrinks to nothing (not display:none, which could stop
  // the player) and Up next / Lyrics / Related take the whole width.
  css.textContent = `
    html.ytmw-audio-only ytmusic-player video { visibility: hidden !important; }
    html.ytmw-audio-only ytmusic-player-page #main-panel {
      flex: 0 0 0 !important; width: 0 !important; min-width: 0 !important; max-width: 0 !important;
      margin: 0 !important; padding: 0 !important; overflow: hidden !important; visibility: hidden !important; }
    html.ytmw-audio-only ytmusic-player-page #side-panel {
      flex: 1 1 auto !important; width: auto !important; max-width: none !important; min-width: 0 !important;
      margin-left: 0 !important; }
    /* sidebar entries marked by hideUpgrade() */
    ytmusic-guide-entry-renderer[ytmw-hidden] { display: none !important; }
    /* YouTube Music shows the volume slider only while hovered; keep it on screen */
    ytmusic-player-bar #volume-slider {
      opacity: 1 !important; visibility: visible !important; pointer-events: auto !important;
      width: 100px !important; flex: 0 0 100px !important; }
    #ytmw-audio-btn { background: none; border: 0; cursor: pointer; color: #aaa; font: 500 13px Roboto, sans-serif;
      padding: 6px 10px; margin: 0 4px; border-radius: 16px; white-space: nowrap; }
    #ytmw-audio-btn:hover { background: rgba(255,255,255,.1); color: #fff; }
    #ytmw-audio-btn.on { color: #fff; background: rgba(255,255,255,.18); }
    #ytmw-quality { background: transparent; color: #aaa; border: 0; border-radius: 16px; cursor: pointer;
      font: 500 13px Roboto, sans-serif; padding: 6px 8px; margin: 0 2px; outline: none; }
    #ytmw-quality:hover:not(:disabled) { background: rgba(255,255,255,.1); color: #fff; }
    #ytmw-quality:disabled { opacity: .45; cursor: default; }
    #ytmw-quality option { background: #212121; color: #fff; }
    #ytmw-mini-btn { background: none; border: 0; cursor: pointer; color: #aaa; font: 500 15px Roboto, sans-serif;
      padding: 4px 8px; margin: 0 2px; border-radius: 16px; }
    #ytmw-mini-btn:hover { background: rgba(255,255,255,.1); color: #fff; }

    /* Premium promos: the bottom offer bar, banners and pop-ups built around them */
    ytmusic-mealbar-promo-renderer, ytmusic-statement-banner-renderer,
    tp-yt-paper-dialog:has(ytmusic-mealbar-promo-renderer),
    tp-yt-paper-toast:has(ytmusic-mealbar-promo-renderer) { display: none !important; }

    /* Mini player: the player bar alone fills the (small, on-top) window */
    html.ytmw-mini, html.ytmw-mini body { overflow: hidden !important; }
    html.ytmw-mini ytmusic-player-bar {
      position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important;
      z-index: 2147483647 !important; }
    html.ytmw-mini ytmusic-player-bar #volume-slider,
    html.ytmw-mini #ytmw-quality, html.ytmw-mini #ytmw-audio-btn { display: none !important; }`;
  const addButton = () => {
    if (document.getElementById('ytmw-audio-btn')) return;
    const host = document.querySelector('ytmusic-player-bar .right-controls-buttons');
    if (!host) return;
    const btn = document.createElement('button');
    btn.id = 'ytmw-audio-btn';
    btn.textContent = '♪ Solo audio';
    btn.addEventListener('click', (e) => { e.stopPropagation(); toggle(); });
    const sel = document.createElement('select');
    sel.id = 'ytmw-quality';
    for (const [value, label] of QUALITIES) sel.add(new Option(label, value));
    sel.addEventListener('click', (e) => e.stopPropagation());
    sel.addEventListener('change', (e) => {
      e.stopPropagation();
      quality = sel.value;
      localStorage.setItem(QKEY, quality);
      apply('quality');
    });
    const miniBtn = document.createElement('button');
    miniBtn.id = 'ytmw-mini-btn';
    miniBtn.textContent = '⧉';
    miniBtn.title = 'Mini reproductor (Ctrl+Shift+M)';
    miniBtn.addEventListener('click', (e) => { e.stopPropagation(); setMini(!mini); });
    host.prepend(miniBtn);
    host.prepend(sel);
    host.prepend(btn);
    apply();
  };

  // ---- Mini player. The page only changes its layout; the app resizes the window and keeps
  // it on top when told ('mini' message), and puts it back when it ends.
  let mini = false;
  const setMini = (on) => {
    mini = !!on;
    document.documentElement.classList.toggle('ytmw-mini', mini);
    const b = document.getElementById('ytmw-mini-btn');
    if (b) b.title = mini ? 'Volver a la ventana completa (Ctrl+Shift+M)' : 'Mini reproductor (Ctrl+Shift+M)';
    post({ ev: 'mini', on: mini });
  };

  // ---- Commands for the tray menu (run by the app with evaluate_script)
  const click = (sel) => {
    const el = document.querySelector(sel);
    if (el) el.click();
    else post({ ev: 'missing', sel });
  };
  // ---- The app's questions (close: tray or quit; install an update?) drawn in the page,
  // in YouTube Music's dark style. The app sends the text; the choice goes back as
  // {ev:'answer', id, value, checked}, value null for cancel. 'asking' tells the app the
  // dialog is up (without it, the app falls back to a Windows dialog).
  const dlgCss = document.createElement('style');
  dlgCss.textContent = `
    #ytmw-dlg { position: fixed; inset: 0; z-index: 2147483647; display: flex; align-items: center;
      justify-content: center; background: rgba(0,0,0,.6); font-family: Roboto, Arial, sans-serif; }
    #ytmw-dlg .box { background: #212121; color: #fff; border-radius: 12px; width: min(440px, calc(100vw - 32px));
      max-height: calc(100vh - 32px); overflow: auto; padding: 24px; box-sizing: border-box;
      box-shadow: 0 16px 48px rgba(0,0,0,.6); }
    #ytmw-dlg h2 { margin: 0 0 8px; font-size: 20px; font-weight: 500; }
    #ytmw-dlg p { margin: 0 0 20px; font-size: 14px; line-height: 20px; color: #aaa; white-space: pre-line; }
    #ytmw-dlg .opt { display: block; width: 100%; text-align: left; background: rgba(255,255,255,.06); color: #fff;
      border: 1px solid transparent; border-radius: 8px; padding: 12px 16px; margin: 0 0 8px; cursor: pointer;
      font: inherit; outline: none; }
    #ytmw-dlg .opt:hover, #ytmw-dlg .opt:focus-visible { background: rgba(255,255,255,.12); }
    #ytmw-dlg .opt.primary { border-color: rgba(255,255,255,.35); }
    #ytmw-dlg .opt b { display: block; font-size: 15px; font-weight: 500; }
    #ytmw-dlg .opt span { display: block; font-size: 13px; color: #aaa; margin-top: 2px; }
    #ytmw-dlg .foot { display: flex; align-items: center; gap: 12px; margin-top: 12px; }
    #ytmw-dlg label { flex: 1; display: flex; gap: 8px; align-items: flex-start; font-size: 13px; color: #aaa; cursor: pointer; }
    #ytmw-dlg input { accent-color: #fff; margin: 2px 0 0; }
    #ytmw-dlg .cancel { margin-left: auto; background: none; color: #fff; border: 0; border-radius: 18px;
      padding: 9px 16px; font: 500 14px Roboto, Arial, sans-serif; cursor: pointer; outline: none; }
    #ytmw-dlg .cancel:hover, #ytmw-dlg .cancel:focus-visible { background: rgba(255,255,255,.1); }`;
  const ask = (spec) => {
    document.getElementById('ytmw-dlg')?.remove();
    if (!dlgCss.isConnected) document.head.appendChild(dlgCss);
    const el = (tag, cls, text) => {
      const e = document.createElement(tag);
      if (cls) e.className = cls;
      if (text != null) e.textContent = text;
      return e;
    };
    const root = el('div');
    root.id = 'ytmw-dlg';
    const box = el('div', 'box');
    box.setAttribute('role', 'dialog');
    box.append(el('h2', null, spec.title), el('p', null, spec.text));
    let check = null;
    const done = (value) => {
      document.removeEventListener('keydown', onKey, true);
      root.remove();
      post({ ev: 'answer', id: spec.id, value, checked: !!check?.checked });
    };
    const onKey = (e) => {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); done(null); }
    };
    for (const o of spec.options) {
      const b = el('button', 'opt' + (o.primary ? ' primary' : ''));
      b.append(el('b', null, o.label));
      if (o.sub) b.append(el('span', null, o.sub));
      b.addEventListener('click', (e) => { e.stopPropagation(); done(o.value); });
      box.append(b);
    }
    const foot = el('div', 'foot');
    if (spec.check) {
      const label = el('label');
      check = el('input');
      check.type = 'checkbox';
      label.append(check, el('span', null, spec.check));
      foot.append(label);
    }
    if (spec.cancel) {
      const c = el('button', 'cancel', spec.cancel);
      c.addEventListener('click', (e) => { e.stopPropagation(); done(null); });
      foot.append(c);
    }
    box.append(foot);
    root.append(box);
    // a click beside the box cancels, as with YouTube Music's own dialogs
    root.addEventListener('click', (e) => { if (e.target === root) done(null); });
    document.addEventListener('keydown', onKey, true);
    (document.body || document.documentElement).append(root);
    box.querySelector('.opt')?.focus();
    post({ ev: 'asking', id: spec.id });
  };

  window.__ytmw = {
    playPause: () => click('ytmusic-player-bar #play-pause-button'),
    next: () => click('ytmusic-player-bar .next-button'),
    prev: () => click('ytmusic-player-bar .previous-button'),
    toggleMini: () => setMini(!mini),
    trayAudio,
    setMini,
    ask,
  };

  // ---- Now playing, for the tray tooltip: YouTube Music fills navigator.mediaSession
  const msProto = Object.getPrototypeOf(navigator.mediaSession);
  const mdDesc = Object.getOwnPropertyDescriptor(msProto, 'metadata');
  const psDesc = Object.getOwnPropertyDescriptor(msProto, 'playbackState');
  let lastMeta = '';
  if (mdDesc?.set) Object.defineProperty(msProto, 'metadata', { ...mdDesc, set(v) {
    mdDesc.set.call(this, v);
    // the largest artwork, for the Windows media panel
    const art = [...(v?.artwork || [])].sort((a, b) => parseInt(b.sizes) - parseInt(a.sizes))[0]?.src || '';
    const meta = JSON.stringify({ title: v?.title || '', artist: v?.artist || '', album: v?.album || '', art });
    if (meta !== lastMeta) { lastMeta = meta; post({ ev: 'meta', ...JSON.parse(meta) }); }
  } });
  if (psDesc?.set) Object.defineProperty(msProto, 'playbackState', { ...psDesc, set(v) {
    psDesc.set.call(this, v);
    post({ ev: 'state', state: String(v) });
  } });

  // which Premium promos showed up (to know the CSS above catches them), once each
  const seenPromos = new Set();
  const reportPromos = () => {
    for (const el of document.querySelectorAll('ytmusic-mealbar-promo-renderer, ytmusic-statement-banner-renderer, [class*="upsell"], [class*="promo-renderer"]')) {
      const tag = el.tagName.toLowerCase();
      if (!seenPromos.has(tag)) {
        seenPromos.add(tag);
        post({ ev: 'promo', tag, hidden: el.getBoundingClientRect().height === 0 });
      }
    }
  };
  // The sidebar's "Upgrade" entry (Premium offer, "Actualizar" in Spanish) has no link to
  // match in CSS: its destination is in its data, browseId "SPunlimited". Mark it so the CSS
  // hides it; the sidebar is redrawn (collapsed, expanded), so this runs again.
  let upgradeReported = false;
  const hideUpgrade = () => {
    let hidden = 0;
    for (const e of document.querySelectorAll('ytmusic-guide-entry-renderer:not([ytmw-hidden])')) {
      const ep = (e.data || e.__data?.data)?.navigationEndpoint;
      if (ep?.browseEndpoint?.browseId === 'SPunlimited') {
        e.setAttribute('ytmw-hidden', '');
        hidden++;
      }
    }
    if (hidden && !upgradeReported) {
      upgradeReported = true;
      post({ ev: 'upgrade-entry', hidden });
    }
  };

  document.addEventListener('DOMContentLoaded', () => {
    document.head.appendChild(css);
    // the player bar is drawn late and sometimes redrawn: put the button back if it goes
    setInterval(addButton, 2000);
    setInterval(hideUpgrade, 2000);
    setInterval(reportPromos, 10000);
    addButton();
  });
  document.addEventListener('keydown', (e) => {
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyA') { e.preventDefault(); toggle(); }
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyM') { e.preventDefault(); setMini(!mini); }
  }, true);
  // each new song or video: apply again (quality resets with every load)
  document.addEventListener('loadedmetadata', (e) => {
    if (e.target instanceof HTMLMediaElement) apply('new track');
  }, true);

  let t0 = 0;
  const media = (e) => e.target instanceof HTMLMediaElement;
  document.addEventListener('loadstart', (e) => { if (media(e)) t0 = performance.now(); }, true);
  document.addEventListener('playing', (e) => {
    if (!media(e) || !t0) return;
    const ms = Math.round(performance.now() - t0);
    t0 = 0;
    const title = document.querySelector('ytmusic-player-bar .title')?.textContent?.trim() || '';
    post({ ev: 'start', ms, title, adsPruned });
  }, true);
})();
