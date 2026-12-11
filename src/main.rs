//! YT Music in a trimmed-down WebView2 window.
//!
//! Runs YouTube Music's own web player, which is why songs start as fast as in a browser,
//! and keeps the engine as small as it can: one renderer, GPU work in the browser process,
//! background Chromium services off, and memory trimmed while minimized. Ads are pruned
//! out of the player's data (as Brave/uBlock do on YouTube) and the few ad/tracking hosts
//! are refused at the network level.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dialog;
mod media;
mod state;
mod update;

use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{EventLoopBuilderExtWindows, IconExtWindows, WindowExtWindows};
use tao::window::{Icon, WindowBuilder};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, WebResourceRequestedEventHandler};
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
    "--enable-features=NetworkServiceInProcess2 ",
    // (one list: Chromium keeps only the last --disable-features)
    "--disable-features=AudioServiceOutOfProcess,StorageServiceOutOfProcess,",
    // the window has its own media panel entry (media.rs): no second one from the engine
    "HardwareMediaKeyHandling,",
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
const INIT_SCRIPT: &str = include_str!("page.js");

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
/// While hidden: the page's JavaScript is collected now and then. A test with a song playing
/// in the tray: JS heap 68 -> 47 MB, private memory 235 -> 222 MB, and it grows back as
/// songs play, hence again every few minutes. (Chromium's "critical memory pressure" and
/// trimming working sets gained nothing more.)
const PURGE_FIRST: std::time::Duration = std::time::Duration::from_secs(20);
const PURGE_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Full garbage collection of the page's JavaScript, through the DevTools protocol (no
/// debug port needed). Collecting touches the whole heap and pulls it back into memory, so
/// when done the loop re-applies the low memory target (UserEvent::Purged) to trim again.
fn collect_js_garbage(webview: &WebView) {
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|result, _json| {
        if let Err(e) = result {
            log::warn!("JS garbage collection failed: {e}");
        }
        send(UserEvent::Purged);
        Ok(())
    }));
    let r = unsafe {
        webview.webview().CallDevToolsProtocolMethod(
            windows::core::w!("HeapProfiler.collectGarbage"),
            windows::core::w!("{}"),
            &handler,
        )
    };
    if let Err(e) = r {
        log::warn!("couldn't ask for a JS garbage collection: {e}");
    }
}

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

/// Events the loop gets besides the window's: from the tray, its menu, the page, and a
/// second launch asking this one to show itself.
#[derive(Debug)]
enum UserEvent {
    Show,
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    Page(String),
    Media(media::Button),
    /// A JS garbage collection finished.
    Purged,
    /// From an update worker; `manual`: the user asked, so say how it went either way.
    Update { outcome: update::Outcome, manual: bool },
}

/// Runs an update step off the loop's thread and reports back.
fn update_worker(manual: bool, step: impl FnOnce() -> update::Outcome + Send + 'static) {
    let r = std::thread::Builder::new().name("update".into()).spawn(move || {
        send(UserEvent::Update { outcome: step(), manual });
    });
    if let Err(e) = r {
        log::error!("couldn't start the update thread: {e}");
    }
}

/// The body of the "new version" question.
fn update_text(notes: &str) -> String {
    let notes: String = notes.chars().take(600).collect();
    if notes.trim().is_empty() {
        format!("Tienes la versión {}.", env!("CARGO_PKG_VERSION"))
    } else {
        format!("Tienes la versión {}. Novedades:\n\n{}", env!("CARGO_PKG_VERSION"), notes.trim())
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// For callbacks that run outside the loop (tray, menu, message hook) to reach it.
static PROXY: OnceLock<Mutex<EventLoopProxy<UserEvent>>> = OnceLock::new();

fn send(event: UserEvent) {
    let Some(proxy) = PROXY.get() else { return };
    match proxy.lock() {
        Ok(p) => {
            if let Err(e) = p.send_event(event) {
                log::warn!("event loop gone, event dropped: {e}");
            }
        }
        Err(e) => log::warn!("event proxy poisoned: {e}"),
    }
}

/// One copy at a time: a second launch asks the first to show itself and quits.
mod single {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};
    use windows::core::w;

    /// A message only this app knows, broadcast to top-level windows (hidden ones too).
    pub fn show_message() -> u32 {
        unsafe { RegisterWindowMessageW(w!("ytm_webview.show-window")) }
    }

    /// The mutex while this is the only copy (keep it for the whole run), or None.
    pub fn acquire() -> Option<HANDLE> {
        let handle = match unsafe { CreateMutexW(None, true, w!("Local\\ytm_webview.single-instance")) } {
            Ok(h) => h,
            Err(e) => {
                // can't tell: run anyway rather than refuse to start
                log::warn!("single-instance mutex unavailable: {e}");
                return Some(HANDLE::default());
            }
        };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if let Err(e) = unsafe { CloseHandle(handle) } {
                log::debug!("closing the mutex handle: {e}");
            }
            None
        } else {
            Some(handle)
        }
    }

    pub fn wake_running_copy() {
        if let Err(e) = unsafe { PostMessageW(Some(HWND_BROADCAST), show_message(), WPARAM(0), LPARAM(0)) } {
            log::warn!("couldn't reach the running copy: {e}");
        }
    }
}

/// The tray icon's menu items, kept to tell which was clicked and to update their text.
struct TrayMenu {
    show: MenuItem,
    play: MenuItem,
    next: MenuItem,
    prev: MenuItem,
    mini: MenuItem,
    check_update: MenuItem,
    /// "When closing the window": ask / hide / quit, one ticked
    on_close: [(state::OnClose, CheckMenuItem); 3],
    quit: MenuItem,
}

impl TrayMenu {
    fn tick_on_close(&self, now: state::OnClose) {
        for (v, item) in &self.on_close {
            item.set_checked(*v == now);
        }
    }
}

fn build_tray(on_close: state::OnClose) -> Result<(TrayIcon, TrayMenu)> {
    use state::OnClose;
    let choice = |v: OnClose, text: &str| (v, CheckMenuItem::new(text, true, v == on_close, None));
    let items = TrayMenu {
        show: MenuItem::new("Mostrar YT Music", true, None),
        play: MenuItem::new("Reproducir / Pausar", true, None),
        next: MenuItem::new("Siguiente", true, None),
        prev: MenuItem::new("Anterior", true, None),
        mini: MenuItem::new("Mini reproductor", true, None),
        check_update: MenuItem::new("Buscar actualizaciones", true, None),
        on_close: [
            choice(OnClose::Ask, "Preguntar"),
            choice(OnClose::Tray, "Ocultar en la bandeja (Solo audio)"),
            choice(OnClose::Quit, "Cerrar la aplicación"),
        ],
        quit: MenuItem::new("Salir", true, None),
    };
    let on_close_menu = Submenu::with_items(
        "Al cerrar la ventana",
        true,
        &[&items.on_close[0].1, &items.on_close[1].1, &items.on_close[2].1],
    )?;
    let menu = Menu::new();
    let sep = || PredefinedMenuItem::separator();
    menu.append_items(&[
        &items.show,
        &sep(),
        &items.play,
        &items.next,
        &items.prev,
        &sep(),
        &items.mini,
        &on_close_menu,
        &items.check_update,
        &sep(),
        &items.quit,
    ])?;
    let icon = tray_icon::Icon::from_resource(1, None).context("tray icon from the exe's resources")?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("YT Music")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .context("creating the tray icon")?;
    Ok((tray, items))
}

fn run_js(webview: &WebView, js: &str) {
    if let Err(e) = webview.evaluate_script(js) {
        log::warn!("page command failed ({js}): {e}");
    }
}

/// The saved place still lands on a screen (a monitor may be gone since).
fn on_screen<T>(event_loop: &tao::event_loop::EventLoop<T>, g: &state::Geometry) -> bool {
    let (px, py) = (g.x + 100, g.y + 30);
    event_loop.available_monitors().any(|m| {
        let (p, s) = (m.position(), m.size());
        px >= p.x && py >= p.y && px < p.x + s.width as i32 && py < p.y + s.height as i32
    })
}

/// Size of the mini player: the player bar's own height, wide enough for its controls.
const MINI_SIZE: LogicalSize<f64> = LogicalSize::new(760.0, 72.0);
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(480.0, 360.0);

fn main() -> Result<()> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    // before the log: opening it truncates the running copy's log
    let Some(_instance) = single::acquire() else {
        single::wake_running_copy();
        return Ok(());
    };
    init_log(&dir);
    log::info!("ytm_webview {} starting, data in {}", env!("CARGO_PKG_VERSION"), dir.display());
    let mut settings = state::Settings::load(&dir);

    let show_msg = single::show_message();
    let mut builder = EventLoopBuilder::<UserEvent>::with_user_event();
    builder.with_msg_hook(move |msg| {
        let msg = unsafe { &*(msg as *const windows::Win32::UI::WindowsAndMessaging::MSG) };
        if msg.message == show_msg {
            send(UserEvent::Show);
            true
        } else {
            false
        }
    });
    let event_loop = builder.build();
    if PROXY.set(Mutex::new(event_loop.create_proxy())).is_err() {
        log::warn!("event proxy was already set");
    }
    TrayIconEvent::set_event_handler(Some(|e| send(UserEvent::Tray(e))));
    // (muda takes an Arc'd handler; tray-icon a plain closure)
    let _ = MenuEvent::set_event_handler(Some(std::sync::Arc::new(|e: MenuEvent| send(UserEvent::Menu(e)))));

    // the exe's own icon (resource 1, see build.rs) for the title bar and taskbar
    let icon = match Icon::from_resource(1, None) {
        Ok(i) => Some(i),
        Err(e) => {
            log::warn!("window icon unavailable: {e}");
            None
        }
    };
    let mut wb = WindowBuilder::new()
        .with_title("YT Music")
        // dark title bar, like the page under it
        .with_theme(Some(tao::window::Theme::Dark))
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(MIN_SIZE);
    match settings.window {
        Some(g) if on_screen(&event_loop, &g) => {
            wb = wb
                .with_position(PhysicalPosition::new(g.x, g.y))
                .with_inner_size(PhysicalSize::new(g.width, g.height))
                .with_maximized(g.maximized);
        }
        Some(g) => log::info!("saved window place {g:?} is off every screen: default place"),
        None => {}
    }
    let window = wb.build(&event_loop).context("creating the window")?;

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
        .with_ipc_handler(|req| send(UserEvent::Page(req.body().clone())))
        .build(&window)
        .context("creating the WebView2 view (is the WebView2 runtime installed?)")?;

    if let Err(e) = install_blocking(&webview) {
        log::error!("ad blocking unavailable: {e}");
    }

    // without a tray the app still works; closing then quits, as there'd be no way back
    let tray = match build_tray(settings.on_close) {
        Ok(t) => Some(t),
        Err(e) => {
            log::error!("no tray icon: {e:#}");
            None
        }
    };

    let media = match media::Media::new(window.hwnd(), |b| send(UserEvent::Media(b))) {
        Ok(m) => Some(m),
        Err(e) => {
            log::error!("no Windows media panel / media keys: {e}");
            None
        }
    };

    let mut app = App {
        media,
        window,
        webview,
        tray,
        dir,
        normal: settings.window,
        hidden: false,
        minimized: false,
        mini: None,
        next_purge: None,
        asking: None,
        pending_update: None,
    };
    app.track_geometry();

    // updates: at most one look a day, in the background
    if unix_now().saturating_sub(settings.last_update_check) >= 24 * 3600 {
        settings.last_update_check = unix_now();
        settings.save(&app.dir);
        update_worker(false, update::check);
    }

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                app.purge_if_due();
                app.ask_timed_out(&mut settings, flow);
            }
            Event::UserEvent(UserEvent::Purged) => {
                log::info!("page's JS memory collected");
                if app.hidden {
                    // the collection pulled the heap back in: trim again
                    set_low_memory(&app.webview, false);
                    set_low_memory(&app.webview, true);
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => app.close(&mut settings, flow),
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let now = app.window.is_minimized();
                if now != app.minimized {
                    app.minimized = now;
                    set_low_memory(&app.webview, now);
                }
                app.track_geometry();
            }
            Event::WindowEvent { event: WindowEvent::Moved(_), .. } => app.track_geometry(),
            Event::UserEvent(UserEvent::Show) => app.show(),
            Event::UserEvent(UserEvent::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            })) => {
                if app.hidden || app.minimized {
                    app.show();
                } else {
                    app.hide();
                }
            }
            Event::UserEvent(UserEvent::Tray(_)) => {}
            Event::UserEvent(UserEvent::Menu(e)) => app.menu(&e, &mut settings, flow),
            Event::UserEvent(UserEvent::Page(body)) => app.page(&body, &mut settings, flow),
            Event::UserEvent(UserEvent::Update { outcome, manual }) => app.update(outcome, manual, &mut settings, flow),
            Event::UserEvent(UserEvent::Media(b)) => run_js(
                &app.webview,
                match b {
                    media::Button::PlayPause => "window.__ytmw?.playPause()",
                    media::Button::Next => "window.__ytmw?.next()",
                    media::Button::Previous => "window.__ytmw?.prev()",
                },
            ),
            _ => {}
        }
        // wake for the next cleanup while hidden, or to check a question came up
        let ask_deadline = app.asking.as_ref().filter(|a| !a.shown).map(|a| a.deadline);
        let wake = [app.next_purge, ask_deadline].into_iter().flatten().min();
        if let (ControlFlow::Wait, Some(at)) = (&*flow, wake) {
            *flow = ControlFlow::WaitUntil(at);
        }
    });
}

/// A question shown in the page (dialog drawn by page.js in YouTube Music's style).
enum Ask {
    Close,
    Update(update::Release),
    Info { title: String, text: String },
}

struct Asking {
    ask: Ask,
    /// The page hasn't said the dialog is up by then: ask with a Windows dialog instead.
    deadline: std::time::Instant,
    shown: bool,
}

const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);

struct App {
    media: Option<media::Media>,
    window: tao::window::Window,
    webview: WebView,
    tray: Option<(TrayIcon, TrayMenu)>,
    dir: PathBuf,
    /// Place and size of the window when last neither maximized, minimized nor mini.
    normal: Option<state::Geometry>,
    /// Hidden to the tray.
    hidden: bool,
    minimized: bool,
    /// While the mini player is on: whether the window was maximized before.
    mini: Option<bool>,
    /// While hidden: when to collect the page's JavaScript garbage next.
    next_purge: Option<std::time::Instant>,
    /// The question on screen, if any.
    asking: Option<Asking>,
    /// An update found while hidden: offered when the window shows again.
    pending_update: Option<update::Release>,
}

impl App {
    fn track_geometry(&mut self) {
        let w = &self.window;
        if self.hidden || self.mini.is_some() || w.is_minimized() || w.is_maximized() {
            return;
        }
        let (Ok(pos), size) = (w.outer_position(), w.inner_size()) else { return };
        self.normal = Some(state::Geometry {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: false,
        });
    }

    fn save(&self, settings: &mut state::Settings) {
        let maximized = self.mini.unwrap_or_else(|| self.window.is_maximized());
        settings.window = self.normal.map(|g| state::Geometry { maximized, ..g });
        settings.save(&self.dir);
    }

    /// To the tray: the music keeps playing, the page stops drawing, memory is trimmed.
    fn hide(&mut self) {
        if self.hidden {
            return;
        }
        self.track_geometry();
        self.window.set_visible(false);
        if let Err(e) = self.webview.set_visible(false) {
            log::warn!("couldn't hide the view: {e}");
        }
        set_low_memory(&self.webview, true);
        // nobody's watching: the song version or 144p (undone by show)
        run_js(&self.webview, "window.__ytmw?.trayAudio(true)");
        // after the switch to audio only has settled
        self.next_purge = Some(std::time::Instant::now() + PURGE_FIRST);
        self.hidden = true;
        log::info!("hidden to the tray");
    }

    fn purge_if_due(&mut self) {
        let Some(at) = self.next_purge else { return };
        if !self.hidden {
            self.next_purge = None;
        } else if std::time::Instant::now() >= at {
            collect_js_garbage(&self.webview);
            self.next_purge = Some(std::time::Instant::now() + PURGE_EVERY);
        }
    }

    fn show(&mut self) {
        self.next_purge = None;
        if self.hidden {
            self.window.set_visible(true);
            if let Err(e) = self.webview.set_visible(true) {
                log::warn!("couldn't show the view: {e}");
            }
            self.hidden = false;
            run_js(&self.webview, "window.__ytmw?.trayAudio(false)");
        }
        if self.window.is_minimized() {
            self.window.set_minimized(false);
        }
        set_low_memory(&self.webview, false);
        self.minimized = false;
        self.window.set_focus();
        if self.asking.is_none() {
            if let Some(r) = self.pending_update.take() {
                self.ask(Ask::Update(r));
            }
        }
    }

    /// The window's X (or Alt+F4): hide, quit or ask, as set.
    fn close(&mut self, settings: &mut state::Settings, flow: &mut ControlFlow) {
        use state::OnClose;
        // no tray, no way back from hiding
        match if self.tray.is_none() { OnClose::Quit } else { settings.on_close } {
            // a question already up: the X again changes nothing
            OnClose::Ask if self.asking.is_some() => {}
            OnClose::Ask => self.ask(Ask::Close),
            c => self.finish_close(c, false, settings, flow),
        }
    }

    /// The answer to "close": `remember` = "don't ask again" was ticked.
    fn finish_close(
        &mut self,
        choice: state::OnClose,
        remember: bool,
        settings: &mut state::Settings,
        flow: &mut ControlFlow,
    ) {
        use state::OnClose;
        if remember {
            settings.on_close = choice;
            if let Some((_, items)) = &self.tray {
                items.tick_on_close(choice);
            }
            log::info!("on close, from now on: {choice:?}");
        }
        if choice == OnClose::Quit {
            self.quit(settings, flow);
        } else {
            self.hide();
            self.save(settings);
        }
    }

    /// Shows a question in the page, the window shown and out of the mini player first.
    fn ask(&mut self, ask: Ask) {
        use serde_json::json;
        if self.hidden || self.minimized {
            self.show();
        }
        if self.mini.is_some() {
            run_js(&self.webview, "window.__ytmw?.setMini(false)");
        }
        let spec = match &ask {
            Ask::Close => json!({
                "id": "close",
                "title": "¿Qué quieres hacer?",
                "text": "Al ocultarlo en la bandeja, la música sigue sonando en modo Solo audio, que gasta menos.",
                "options": [
                    { "value": "tray", "primary": true, "label": "Ocultar en la bandeja",
                      "sub": "La música sigue sonando. Para volver, haz clic en el icono junto al reloj." },
                    { "value": "quit", "label": "Cerrar la aplicación", "sub": "La música se detiene." }
                ],
                "check": "No volver a preguntar (se puede cambiar en el menú del icono de la bandeja)",
                "cancel": "Cancelar"
            }),
            Ask::Update(r) => json!({
                "id": "update",
                "title": format!("Hay una nueva versión de YT Music: {}", r.version),
                "text": update_text(&r.notes),
                "options": [
                    { "value": "update", "primary": true, "label": "Actualizar ahora",
                      "sub": "Se descarga, se instala y la aplicación se vuelve a abrir (unos segundos)." },
                    { "value": "later", "label": "Más tarde" }
                ]
            }),
            Ask::Info { title, text } => json!({
                "id": "info", "title": title, "text": text, "options": [], "cancel": "Cerrar"
            }),
        };
        run_js(&self.webview, &format!("window.__ytmw?.ask({spec})"));
        self.asking = Some(Asking { ask, deadline: std::time::Instant::now() + ASK_TIMEOUT, shown: false });
    }

    /// The page never put the question up (busy, not loaded): ask with a Windows dialog.
    fn ask_timed_out(&mut self, settings: &mut state::Settings, flow: &mut ControlFlow) {
        let due = self.asking.as_ref().is_some_and(|a| !a.shown && std::time::Instant::now() >= a.deadline);
        if !due {
            return;
        }
        let Some(asking) = self.asking.take() else { return };
        log::warn!("the page didn't show the question in time: Windows dialog instead");
        // in case it comes up late
        run_js(&self.webview, "document.getElementById('ytmw-dlg')?.remove()");
        match asking.ask {
            Ask::Close => match dialog::ask_close(self.window.hwnd()) {
                (dialog::CloseChoice::Cancel, _) => {}
                (c, remember) => {
                    let c = if c == dialog::CloseChoice::Quit { state::OnClose::Quit } else { state::OnClose::Tray };
                    self.finish_close(c, remember, settings, flow);
                }
            },
            Ask::Update(r) => {
                if dialog::ask_update(self.owner(), &r.version, &r.notes) {
                    update_worker(true, move || update::fetch(&r));
                }
            }
            Ask::Info { title, text } => dialog::info(self.owner(), &title, &text),
        }
    }

    /// The page's answer to the question on screen.
    fn answered(&mut self, value: Option<&str>, checked: bool, settings: &mut state::Settings, flow: &mut ControlFlow) {
        let Some(asking) = self.asking.take() else {
            log::warn!("an answer with no question up: {value:?}");
            return;
        };
        match (asking.ask, value) {
            (Ask::Close, Some("tray")) => self.finish_close(state::OnClose::Tray, checked, settings, flow),
            (Ask::Close, Some("quit")) => self.finish_close(state::OnClose::Quit, checked, settings, flow),
            (Ask::Update(r), Some("update")) => update_worker(true, move || update::fetch(&r)),
            (Ask::Update(r), _) => log::info!("update {} put off", r.version),
            _ => {}
        }
    }

    fn quit(&mut self, settings: &mut state::Settings, flow: &mut ControlFlow) {
        self.save(settings);
        log::info!("quitting; {} requests blocked this session", BLOCKED_COUNT.load(Relaxed));
        *flow = ControlFlow::Exit;
    }

    /// The page turned the mini player on or off: size the window to match.
    fn set_mini(&mut self, on: bool) {
        if on && self.mini.is_none() {
            self.track_geometry();
        }
        let w = &self.window;
        match (on, self.mini) {
            (true, None) => {
                self.mini = Some(w.is_maximized());
                w.set_maximized(false);
                w.set_min_inner_size(None::<LogicalSize<f64>>);
                w.set_inner_size(MINI_SIZE);
                w.set_always_on_top(true);
                log::info!("mini player on");
            }
            (false, Some(was_maximized)) => {
                self.mini = None;
                w.set_always_on_top(false);
                w.set_min_inner_size(Some(MIN_SIZE));
                match self.normal {
                    Some(g) => {
                        w.set_inner_size(PhysicalSize::new(g.width, g.height));
                        w.set_outer_position(PhysicalPosition::new(g.x, g.y));
                    }
                    None => w.set_inner_size(LogicalSize::new(1280.0, 800.0)),
                }
                if was_maximized {
                    w.set_maximized(true);
                }
                log::info!("mini player off");
            }
            _ => {}
        }
    }

    fn menu(&mut self, e: &MenuEvent, settings: &mut state::Settings, flow: &mut ControlFlow) {
        enum Action {
            Show,
            Js(&'static str),
            Mini,
            CheckUpdate,
            OnClose(state::OnClose),
            Quit,
        }
        // decide first, so the borrow of the menu items ends before acting on self
        let action = {
            let Some((_, items)) = &self.tray else { return };
            let id = e.id();
            if id == items.show.id() {
                Action::Show
            } else if id == items.play.id() {
                Action::Js("window.__ytmw?.playPause()")
            } else if id == items.next.id() {
                Action::Js("window.__ytmw?.next()")
            } else if id == items.prev.id() {
                Action::Js("window.__ytmw?.prev()")
            } else if id == items.mini.id() {
                Action::Mini
            } else if id == items.check_update.id() {
                Action::CheckUpdate
            } else if let Some((v, _)) = items.on_close.iter().find(|(_, i)| id == i.id()) {
                Action::OnClose(*v)
            } else if id == items.quit.id() {
                Action::Quit
            } else {
                return;
            }
        };
        match action {
            Action::Show => self.show(),
            Action::Js(js) => run_js(&self.webview, js),
            Action::Mini => {
                self.show();
                run_js(&self.webview, "window.__ytmw?.toggleMini()");
            }
            Action::CheckUpdate => update_worker(true, update::check),
            Action::OnClose(v) => {
                // a click flips the item it hit; tick exactly the chosen one
                if let Some((_, items)) = &self.tray {
                    items.tick_on_close(v);
                }
                settings.on_close = v;
                self.save(settings);
                log::info!("on close: {v:?}");
            }
            Action::Quit => self.quit(settings, flow),
        }
    }

    /// The window as a dialog's owner, unless hidden (a dialog then stands on its own).
    fn owner(&self) -> Option<isize> {
        (!self.hidden).then(|| self.window.hwnd())
    }

    fn update(&mut self, outcome: update::Outcome, manual: bool, settings: &mut state::Settings, flow: &mut ControlFlow) {
        use update::Outcome;
        match outcome {
            Outcome::Available(r) => {
                log::info!("update available: {}", r.version);
                // found in the background while hidden: offer it when the window comes back
                if (self.hidden && !manual) || self.asking.is_some() {
                    self.pending_update = Some(r);
                } else {
                    self.ask(Ask::Update(r));
                }
            }
            Outcome::UpToDate => {
                if manual {
                    let msg = format!("Tienes la versión {}, que es la más reciente.", env!("CARGO_PKG_VERSION"));
                    self.info("YT Music está al día", &msg);
                }
            }
            Outcome::Ready(path) => match update::install(&path) {
                Ok(()) => {
                    log::info!("installer started, quitting for it");
                    self.quit(settings, flow);
                }
                Err(e) => {
                    log::error!("{e}");
                    self.info("No se pudo instalar la actualización", &e);
                }
            },
            Outcome::Failed(e) => {
                log::warn!("update: {e}");
                if manual {
                    self.info("No se pudo actualizar", &format!("{e}\n\nSe volverá a intentar mañana."));
                }
            }
        }
    }

    /// A message the user asked for (update check results).
    fn info(&mut self, title: &str, text: &str) {
        if self.asking.is_some() {
            log::info!("{title}: {text}");
        } else {
            self.ask(Ask::Info { title: title.into(), text: text.into() });
        }
    }

    /// A message from the page script.
    fn page(&mut self, body: &str, settings: &mut state::Settings, flow: &mut ControlFlow) {
        let msg: serde_json::Value = match serde_json::from_str(body) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("page message isn't JSON ({e}): {body}");
                return;
            }
        };
        let text = |k: &str| msg.get(k).and_then(|v| v.as_str()).unwrap_or("");
        match text("ev") {
            "asking" => {
                if let Some(a) = &mut self.asking {
                    a.shown = true;
                }
            }
            "answer" => self.answered(
                msg.get("value").and_then(|v| v.as_str()),
                msg.get("checked").and_then(|v| v.as_bool()).unwrap_or(false),
                settings,
                flow,
            ),
            "mini" => self.set_mini(msg.get("on").and_then(|v| v.as_bool()).unwrap_or(false)),
            "meta" => {
                let (title, artist) = (text("title"), text("artist"));
                log::info!("now playing: {artist} - {title}");
                if let Some(m) = &self.media {
                    if let Err(e) = m.set_track(title, artist, text("album"), text("art")) {
                        log::warn!("media panel track: {e}");
                    }
                }
                if let Some((tray, _)) = &self.tray {
                    // Windows cuts tray tips at 127 characters
                    let tip: String = format!("YT Music\n{artist} – {title}").chars().take(127).collect();
                    if let Err(e) = tray.set_tooltip(Some(tip)) {
                        log::warn!("tray tooltip: {e}");
                    }
                }
            }
            "state" => {
                let playing = text("state") == "playing";
                if let Some((_, items)) = &self.tray {
                    items.play.set_text(if playing { "Pausar" } else { "Reproducir" });
                }
                if let Some(m) = &self.media {
                    if let Err(e) = m.set_playing(playing) {
                        log::warn!("media panel state: {e}");
                    }
                }
                log::debug!("playback state: {}", text("state"));
            }
            "start" => log::info!(
                "song started: {body}; requests blocked so far: {}",
                BLOCKED_COUNT.load(Relaxed)
            ),
            _ => log::info!("page: {body}"),
        }
    }
}
