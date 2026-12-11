//! YT Music in a trimmed-down WebView2 window.
//!
//! Runs YouTube Music's own web player, which is why songs start as fast as in a browser,
//! and keeps the engine as small as it can: one renderer, GPU work in the browser process,
//! background Chromium services off, and memory trimmed while minimized. Ads are pruned
//! out of the player's data (as Brave/uBlock do on YouTube) and the few ad/tracking hosts
//! are refused at the network level.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::{Context, Result};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::windows::IconExtWindows;
use tao::window::{Icon, WindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::WebResourceRequestedEventHandler;
use windows::Win32::System::Com::IStream;
use windows::core::{HSTRING, Interface};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const HOME: &str = "https://music.youtube.com/";

/// Chromium switches. Each one either removes a process or a background service.
const BROWSER_ARGS: &str = concat!(
    // one renderer for every site, and the GPU work inside the browser process:
    // the two changes that remove most of the extra processes
    "--renderer-process-limit=1 --in-process-gpu ",
    // network, storage and audio services as threads of the browser process, not processes
    "--enable-features=NetworkServiceInProcess2,HardwareMediaKeyHandling ",
    // (one list: Chromium keeps only the last --disable-features)
    "--disable-features=AudioServiceOutOfProcess,StorageServiceOutOfProcess,",
    // ...and features a music player never needs
    "msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,",
    "BackForwardCache,Translate,OptimizationHints,AutofillServerCommunication,MediaRouter,",
    "msEdgeTranslate,msShoppingTrigger,InterestFeedContentSuggestions ",
    // background services a music player never needs
    "--disable-background-networking --disable-component-update --disable-domain-reliability ",
    "--disable-sync --no-pings --disable-breakpad --disable-crash-reporter"
);

/// V8 favors memory over peak speed. (--lite-mode and a 1 MB young generation saved
/// little more but cost CPU on every GC.)
const JS_FLAGS: &str = "--optimize-for-size";

/// Software rendering: ~100 MB less (the GPU's buffers live in the browser process) for
/// about the same CPU on a music page. YTMW_GPU=1 brings the GPU back, worth it for videos.
const NO_GPU_ARGS: &str = "--disable-gpu --disable-gpu-compositing";

/// The switches, plus YTMW_EXTRA_ARGS for experiments.
fn browser_args() -> String {
    let mut args = format!("{BROWSER_ARGS} --js-flags={JS_FLAGS}");
    if std::env::var("YTMW_GPU").is_ok_and(|v| v == "1") {
        log::info!("GPU rendering on (YTMW_GPU=1)");
    } else {
        args = format!("{args} {NO_GPU_ARGS}");
    }
    if let Ok(extra) = std::env::var("YTMW_EXTRA_ARGS") {
        if !extra.trim().is_empty() {
            log::info!("extra browser args: {extra}");
            args = format!("{args} {extra}");
        }
    }
    args
}

/// Requests to these never leave the PC. Only these go through Rust; every other request
/// stays inside WebView2, so blocking costs nothing for normal traffic.
const BLOCKED: &[&str] = &[
    "*://*.doubleclick.net/*",
    "*://*.googlesyndication.com/*",
    "*://*.googleadservices.com/*",
    "*://*.google-analytics.com/*",
    "*://*.googletagmanager.com/*",
    "*://*.youtube.com/pagead/*",
    "*://*.youtube.com/api/stats/ads*",
    "*://*.youtube.com/ptracking*",
    "*://*.youtube.com/get_midroll_*",
];

static BLOCKED_COUNT: AtomicU64 = AtomicU64::new(0);

/// Runs before YouTube's own scripts in every page: removes ads from the player's data and
/// reports how long each song takes to start (to the log, for comparing with Brave).
const INIT_SCRIPT: &str = r#"
(() => {
  const KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams'];
  const prune = (o) => {
    if (o && typeof o === 'object') {
      for (const k of KEYS) if (k in o) delete o[k];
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
    // a quality change shows only once what's buffered has played: look again later
    if (why === 'toggle') setTimeout(() => {
      const v = document.querySelector('ytmusic-player video');
      post({ ev: 'audio-only-15s', on: audioOnly, quality: player()?.getPlaybackQuality?.() || '',
             height: v?.videoHeight || 0, songMode: document.querySelector('ytmusic-av-toggle')?.getAttribute('playback-mode') || '' });
    }, 15000);
    if (why && (audioOnly || why !== 'new track')) setTimeout(() => {
      const v = document.querySelector('ytmusic-player video');
      const w = (sel) => Math.round(document.querySelector(sel)?.getBoundingClientRect().width ?? -1);
      post({ ev: 'audio-only', on: audioOnly, why, api: !!p?.setPlaybackQualityRange,
             quality: p?.getPlaybackQuality?.() || '', height: v?.videoHeight || 0,
             playing: v ? !v.paused : null,
             mainPanel: w('ytmusic-player-page #main-panel'), sidePanel: w('ytmusic-player-page #side-panel') });
    }, 4000);
  };
  const toggle = () => {
    audioOnly = !audioOnly;
    localStorage.setItem(KEY, audioOnly ? '1' : '0');
    apply('toggle');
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
    #ytmw-quality option { background: #212121; color: #fff; }`;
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
    host.prepend(sel);
    host.prepend(btn);
    apply();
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
    addButton();
  });
  document.addEventListener('keydown', (e) => {
    if (e.ctrlKey && e.shiftKey && e.code === 'KeyA') { e.preventDefault(); toggle(); }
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
    window.ipc.postMessage(JSON.stringify({ ev: 'start', ms, title }));
  }, true);
})();
"#;

fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("ytm_webview")
}

fn init_log(dir: &std::path::Path) {
    let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
    match File::create(dir.join("ytm_webview.log")) {
        Ok(f) => {
            b.target(env_logger::Target::Pipe(Box::new(f)));
        }
        // no file: stderr, which a release build doesn't show, so say why in the debug one
        Err(e) => eprintln!("log file unavailable, logging to stderr: {e}"),
    }
    b.init();
}

/// Sites the window may navigate to; everything else opens in the default browser.
fn allowed(url: &str) -> bool {
    let host = url.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h).split(':').next().unwrap_or("");
    url.starts_with("about:")
        || ["youtube.com", "google.com", "gstatic.com", "googleusercontent.com", "youtube-nocookie.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
        || host.starts_with("accounts.google.")
}

fn open_external(url: &str) {
    if let Err(e) = std::process::Command::new("explorer").arg(url).spawn() {
        log::warn!("couldn't open {url} in the browser: {e}");
    }
}

fn install_blocking(webview: &WebView) -> Result<()> {
    let core = webview.webview();
    let env = webview.environment();
    unsafe {
        // the source-kinds variant also covers iframes and workers
        match core.cast::<ICoreWebView2_22>() {
            Ok(c22) => {
                for p in BLOCKED {
                    c22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &HSTRING::from(*p),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )?;
                }
            }
            Err(e) => {
                log::info!("WebView2 runtime without ICoreWebView2_22 ({e}); blocking main-frame requests only");
                for p in BLOCKED {
                    core.AddWebResourceRequestedFilter(&HSTRING::from(*p), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
                }
            }
        }
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let resp = env.CreateWebResourceResponse(None::<&IStream>, 403, &HSTRING::from("Blocked"), &HSTRING::new())?;
            args.SetResponse(&resp)?;
            let n = BLOCKED_COUNT.fetch_add(1, Relaxed) + 1;
            if log::log_enabled!(log::Level::Debug) {
                let mut uri = windows::core::PWSTR::null();
                if args.Request().and_then(|r| r.Uri(&mut uri)).is_ok() && !uri.is_null() {
                    log::debug!("blocked #{n}: {}", uri.to_string().unwrap_or_default());
                    windows::Win32::System::Com::CoTaskMemFree(Some(uri.0 as _));
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        core.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}

/// Low while minimized: WebView2 drops caches and trims its working set; audio keeps playing.
fn set_low_memory(webview: &WebView, low: bool) {
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    let r = unsafe { webview.webview().cast::<ICoreWebView2_19>().and_then(|w| w.SetMemoryUsageTargetLevel(level)) };
    match r {
        Ok(()) => log::info!("memory target: {}", if low { "low" } else { "normal" }),
        Err(e) => log::warn!("couldn't set the memory target: {e}"),
    }
}

fn main() -> Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    init_log(&dir);
    log::info!("ytm_webview {} starting, data in {}", env!("CARGO_PKG_VERSION"), dir.display());

    let event_loop = EventLoopBuilder::new().build();
    // the exe's own icon (resource 1, see build.rs) for the title bar and taskbar
    let icon = match Icon::from_resource(1, None) {
        Ok(i) => Some(i),
        Err(e) => {
            log::warn!("window icon unavailable: {e}");
            None
        }
    };
    let window = WindowBuilder::new()
        .with_title("YT Music")
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(480.0, 360.0))
        .build(&event_loop)
        .context("creating the window")?;

    let mut context = WebContext::new(Some(dir.join("webview")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(HOME)
        .with_initialization_script(INIT_SCRIPT)
        .with_additional_browser_args(browser_args())
        .with_devtools(cfg!(debug_assertions))
        .with_background_color((3, 3, 3, 255))
        .with_navigation_handler(|url| {
            let ok = allowed(&url);
            if !ok {
                open_external(&url);
            }
            ok
        })
        .with_new_window_req_handler(|url, _| {
            if allowed(&url) {
                // keep sign-in pop-ups and the like out of a second window: none needed
                log::info!("pop-up for {url} refused");
            } else {
                open_external(&url);
            }
            wry::NewWindowResponse::Deny
        })
        .with_ipc_handler(|req| {
            let body = req.body();
            log::info!("page: {body}");
        })
        .build(&window)
        .context("creating the WebView2 view (is the WebView2 runtime installed?)")?;

    if let Err(e) = install_blocking(&webview) {
        log::error!("ad blocking unavailable: {e}");
    }

    let mut minimized = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                log::info!("closing; {} requests blocked this session", BLOCKED_COUNT.load(Relaxed));
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let now = window.is_minimized();
                if now != minimized {
                    minimized = now;
                    set_low_memory(&webview, now);
                }
            }
            _ => {}
        }
    });
}
