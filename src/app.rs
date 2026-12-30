//! What the tray, the shortcut, the windows and the uploader ask for.

use crate::audio::{self, Capture, Heard, Input, Mic};
use crate::shortcut::{self, Shortcut};
use crate::speakr::{self, SignInError};
use crate::store::{self, Auth, BarPosition, Settings};
use crate::update::{self, Version};
use crate::upload::{self, Upload};
use crate::window::{self, Page, Spot, View};
use crate::icon;
use chrono::{DateTime, Local, Timelike};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event_loop::{ControlFlow, EventLoopProxy, EventLoopWindowTarget};
use tao::window::WindowId;
use tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

/// Time between two updates of the bar and of the meters.
const TICK: Duration = Duration::from_millis(120);
/// Recorded seconds without hearing a side before the bar says so.
const SILENCE: u64 = 40;

type Target = EventLoopWindowTarget<AppEvent>;

pub enum AppEvent {
    Toggle,
    Menu(String),
    Page(View, String),
    Loaded(View),
    SignedIn(Result<Access, SignInError>),
    Upload(Upload),
    /// A version newer than this one is published.
    Newer(Version),
}

/// A sign-in that worked, not stored yet.
pub struct Access {
    server: String,
    user: String,
    auth: Auth,
    token: String,
}

/// Messages sent by ui.html. Anything else is ignored.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum PageMessage {
    Login { server: String, user: String, password: String },
    Token { server: String, token: String },
    Signout,
    Setup,
    Open,
    Folder,
    Set { key: String, value: Value },
    Shortcut { value: String },
    Capture { on: bool },
    Monitor { on: bool },
    Record,
    Stop,
    Pause,
    Mark,
    Drag,
    Audio,
    Draft { title: String, #[serde(default)] notes: String },
    Save { title: String, #[serde(default)] notes: String },
    Discard,
    Retry,
    Download,
    Hide,
    Close,
}

struct Recording {
    capture: Capture,
    audio: PathBuf,
    started: DateTime<Local>,
    marks: Vec<u64>,
}

/// A stopped recording whose title and notes are still being written.
struct Untitled {
    audio: PathBuf,
    title: String,
    notes: String,
    marks: Vec<u64>,
}

pub struct App {
    proxy: EventLoopProxy<AppEvent>,
    uploads: Sender<()>,
    tray: TrayIcon,
    toggle: MenuItem,
    pause: MenuItem,
    status: MenuItem,
    account: MenuItem,
    menu: Menu,
    /// Only in the menu while there is a version to download.
    download: MenuItem,
    /// Installed by IT: it never asks for new versions.
    managed: bool,
    newer: Option<Version>,
    startup: CheckMenuItem,
    launcher: Option<auto_launch::AutoLaunch>,
    /// Only this thread writes the settings.
    settings: Settings,
    shortcut: Shortcut,
    recording: Option<Recording>,
    untitled: Option<Untitled>,
    /// Home, setup or the save window: only one at a time.
    main: Option<Page>,
    /// The bar, and whether it is showing the warning row.
    bar: Option<(Page, bool)>,
    /// The notice and what it says.
    toast: Option<(Page, Value)>,
    /// The page wants levels.
    monitoring: bool,
    monitor: Option<Capture>,
    mics: Vec<Mic>,
    /// Already told that uploads cannot go through: the retries stay silent.
    quiet: bool,
    next_tick: Instant,
    next_scan: Instant,
}

impl App {
    /// Once the event loop runs: macOS creates the tray and the shortcut only then.
    pub fn new(proxy: EventLoopProxy<AppEvent>, instance: &store::Instance) -> Self {
        let settings = store::load_settings();
        instance.recover(&store::recordings_dir(), settings.language);

        #[cfg(target_os = "macos")]
        install_edit_menu();

        let launcher = autostart();
        let toggle = MenuItem::with_id("toggle", "Grabar", true, None);
        let pause = MenuItem::with_id("pause", "Pausar", false, None);
        let status = MenuItem::with_id("status", "Listo para grabar", false, None);
        let account = MenuItem::with_id("account", "Iniciar sesión…", true, None);
        let enabled = launcher.as_ref().is_some_and(|l| l.is_enabled().unwrap_or(false));
        let startup = CheckMenuItem::with_id("startup", "Abrir al iniciar el equipo", launcher.is_some(), enabled, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &pause,
            &status,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("open", "Abrir mis actas", true, None),
            &MenuItem::with_id("folder", "Grabaciones pendientes", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("home", "Abrir Anotio…", true, None),
            &startup,
            &account,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("quit", "Salir de Anotio", true, None),
        ]).expect("menu");
        let download = MenuItem::with_id("download", "", true, None);
        let tray = TrayIconBuilder::new().with_menu(Box::new(menu.clone())).build().expect("tray icon");
        show_idle(&tray);

        let to_loop = proxy.clone();
        let uploads = upload::start(move |event| drop(to_loop.send_event(AppEvent::Upload(event))));
        let shortcut = Shortcut::new(&settings.shortcut);
        let managed = store::managed(&store::installer_file());
        if !managed {
            let to_loop = proxy.clone();
            update::start(move |version| drop(to_loop.send_event(AppEvent::Newer(version))));
        }
        let now = Instant::now();
        let app = Self {
            proxy, uploads, tray, toggle, pause, status, account, menu, download, managed, newer: None, startup, launcher, settings, shortcut,
            recording: None, untitled: None, main: None, bar: None, toast: None,
            monitoring: false, monitor: None, mics: Vec::new(), quiet: false, next_tick: now, next_scan: now,
        };
        app.refresh_menu();
        if !app.shortcut.works() {
            app.set_status(&format!("Otra aplicación ya usa {}: graba desde este menú", app.shortcut.label()));
        }
        app
    }

    /// What opening the app by hand shows.
    pub fn launched(&mut self, target: &Target) {
        if store::token().is_some() {
            self.show_home(target, "cuenta");
        } else {
            self.show_setup(target);
        }
    }

    /// Returns true when the app has to end.
    pub fn handle(&mut self, event: AppEvent, target: &Target) -> bool {
        match event {
            AppEvent::Toggle => self.toggle(target),
            AppEvent::Menu(id) => match id.as_str() {
                "toggle" => self.toggle(target),
                "pause" => self.toggle_pause(),
                "open" => self.open_speakr(target),
                "folder" => drop(open::that_detached(store::recordings_dir())),
                "home" => self.show_home(target, "cuenta"),
                "startup" => self.set_startup(!self.starts_at_login()),
                "download" => self.download(),
                "account" => {
                    if store::token().is_some() {
                        self.sign_out();
                    } else {
                        self.show_setup(target);
                    }
                }
                "quit" => {
                    // Nothing is lost by closing: the recording is saved and uploaded.
                    if self.recording.is_some() {
                        self.stop(target);
                    }
                    self.close_window(target);
                    self.close_bar();
                    return true;
                }
                _ => {}
            },
            AppEvent::Page(view, text) => {
                if let Ok(message) = serde_json::from_str(&text) {
                    self.page(view, message, target);
                }
            }
            // A change sent while the notice was loading would have been lost.
            AppEvent::Loaded(view) => {
                if let (View::Toast, Some((page, last))) = (view, &self.toast) {
                    page.send(toast_event(last));
                }
            }
            AppEvent::SignedIn(Ok(access)) => self.signed_in(access),
            AppEvent::SignedIn(Err((field, text))) => self.page_error(Some(field), &text),
            AppEvent::Upload(event) => self.upload(event, target),
            AppEvent::Newer(version) => {
                self.newer = Some(version);
                self.refresh_menu();
                if self.main.as_ref().is_some_and(|p| p.view == View::Home) {
                    self.send_settings();
                }
            }
        }
        self.announce(target);
        false
    }

    fn page(&mut self, view: View, message: PageMessage, target: &Target) {
        match message {
            PageMessage::Login { server, user, password } => self.sign_in(move || {
                let server = speakr::normalize_server(&server).map_err(|e| ("server", e))?;
                let user = user.trim().to_owned();
                let token = speakr::login(&server, &user, &password)?;
                Ok(Access { server, user, auth: Auth::Password, token })
            }),
            PageMessage::Token { server, token } => self.sign_in(move || {
                let server = speakr::normalize_server(&server).map_err(|e| ("server", e))?;
                let token = token.trim().to_owned();
                speakr::check_token(&server, &token)?;
                Ok(Access { server, user: String::new(), auth: Auth::Token, token })
            }),
            PageMessage::Signout => self.sign_out(),
            PageMessage::Setup => {
                if view == View::Toast {
                    self.toast = None;
                }
                self.show_setup(target);
            }
            PageMessage::Open => self.open_speakr(target),
            PageMessage::Folder => drop(open::that_detached(store::recordings_dir())),
            PageMessage::Set { key, value } => self.set(target, &key, value),
            PageMessage::Shortcut { value } => self.change_shortcut(value),
            PageMessage::Capture { on } => {
                if self.main.is_some() {
                    self.shortcut.suspend(on);
                }
            }
            PageMessage::Monitor { on } => {
                // A late message from a closed window must not leave the microphone open.
                if self.main.as_ref().is_some_and(|p| matches!(p.view, View::Home | View::Setup)) {
                    self.monitoring = on;
                    self.listen();
                }
            }
            PageMessage::Record => {
                if self.recording.is_none() {
                    self.start(target);
                }
            }
            PageMessage::Stop => self.stop(target),
            PageMessage::Pause => self.toggle_pause(),
            PageMessage::Mark => {
                if let Some(recording) = &mut self.recording {
                    recording.marks.push(recording.capture.seconds());
                }
            }
            PageMessage::Drag => {
                let page = match view {
                    View::Bar => self.bar.as_ref().map(|(p, _)| p),
                    View::Toast => self.toast.as_ref().map(|(p, _)| p),
                    _ => None,
                };
                if let Some(page) = page {
                    let _ = page.window.drag_window();
                }
            }
            PageMessage::Audio => self.show_home(target, "audio"),
            PageMessage::Draft { title, notes } => {
                if let Some(untitled) = &mut self.untitled {
                    (untitled.title, untitled.notes) = (title, notes);
                }
            }
            PageMessage::Save { title, notes } => {
                if let Some(untitled) = &mut self.untitled {
                    (untitled.title, untitled.notes) = (title, notes);
                    self.close_window(target);
                }
            }
            PageMessage::Discard => {
                if let Some(untitled) = self.untitled.take() {
                    store::remove(&untitled.audio);
                    self.set_status("Grabación descartada");
                    self.close_window(target);
                }
            }
            PageMessage::Retry => {
                self.quiet = false;
                let _ = self.uploads.send(());
            }
            PageMessage::Download => {
                if view == View::Toast {
                    self.toast = None;
                }
                self.download();
            }
            PageMessage::Hide => self.toast = None,
            PageMessage::Close => match view {
                View::Toast => self.toast = None,
                View::Bar => {}
                // After setup something has to stay on screen, or a new user does not know the app is running.
                View::Setup if store::token().is_some() => self.show_home(target, "cuenta"),
                _ => self.close_window(target),
            },
        }
    }

    pub fn close_requested(&mut self, id: WindowId, target: &Target) {
        if self.main.as_ref().is_some_and(|p| p.window.id() == id) {
            self.close_window(target);
        } else if self.toast.as_ref().is_some_and(|(p, _)| p.window.id() == id) {
            self.toast = None;
        }
        self.announce(target);
    }

    // Windows.

    pub fn show_home(&mut self, target: &Target, section: &str) {
        if let Some(page) = &self.main {
            // The save window is never replaced: the recording is still in it.
            if page.view == View::Save || (page.view == View::Home && section == "cuenta") {
                return page.focus();
            }
        }
        self.close_window(target);
        self.mics = audio::microphones();
        let (pending, rejected) = store::counts(&store::recordings_dir());
        self.open_main(target, View::Home, json!({
            "section": section, "settings": &self.settings, "signedIn": store::token().is_some(),
            "startup": self.starts_at_login(), "startupAvailable": self.launcher.is_some(), "mics": &self.mics,
            "pending": pending, "rejected": rejected, "recording": self.recording.is_some(),
            "version": env!("CARGO_PKG_VERSION"), "newer": self.offered().map(|v| v.to_string()), "managed": self.managed,
        }));
    }

    fn show_setup(&mut self, target: &Target) {
        if let Some(page) = &self.main {
            if matches!(page.view, View::Save | View::Setup) {
                return page.focus();
            }
        }
        self.close_window(target);
        self.mics = audio::microphones();
        let settings = self.settings.suggesting(&store::installer_file());
        self.open_main(target, View::Setup, json!({
            "settings": settings, "signedIn": store::token().is_some(), "mics": &self.mics, "step": "cuenta",
        }));
    }

    /// A new window, with what every page is told at the start.
    fn new_page(&self, target: &Target, view: View, mut data: Value) -> Result<Page, String> {
        data["shortcutLabel"] = json!(self.shortcut.label());
        Page::open(target, &self.proxy, view, data)
    }

    /// The caller closes the previous window first.
    fn open_main(&mut self, target: &Target, view: View, data: Value) {
        match self.new_page(target, view, data) {
            Ok(page) => {
                page.focus();
                self.main = Some(page);
            }
            Err(error) => {
                // Without a window the recording is still saved, with its default title.
                self.close_window(target);
                self.set_status(&format!("No se pudo abrir la ventana: {error}"));
            }
        }
    }

    /// Closing the save window, in any way, keeps the recording with the title and notes it has at that moment.
    fn close_window(&mut self, target: &Target) {
        self.main = None;
        self.monitoring = false;
        self.monitor = None;
        self.shortcut.suspend(false);
        let Some(untitled) = self.untitled.take() else { return };
        let notes = store::notes_with_marks(&untitled.notes, &untitled.marks);
        match store::save_pending(&untitled.audio, &untitled.title, &notes, self.settings.language) {
            Ok(()) => {
                self.set_status("Subiendo…");
                self.quiet = false;
                let _ = self.uploads.send(());
            }
            Err(error) => {
                let text = format!("No se pudo guardar: {error}");
                self.set_status(&text);
                self.show_toast(target, json!({ "state": "error", "title": "No se pudo guardar", "text": text }));
            }
        }
    }

    fn show_toast(&mut self, target: &Target, notice: Value) {
        if notice["state"] != "update" {
            self.forget_announcement();
        }
        if let Some((page, last)) = &mut self.toast {
            page.send(toast_event(&notice));
            *last = notice;
        } else if let Ok(page) = self.new_page(target, View::Toast, notice.clone()) {
            window::place(&page.window, Spot::TopRight, window::TOAST);
            self.toast = Some((page, notice));
        }
    }

    /// The new version the user may be told about.
    fn offered(&self) -> Option<Version> {
        self.newer.filter(|_| self.settings.update_notice)
    }

    fn download(&self) {
        if let Some(version) = self.offered() {
            let _ = open::that_detached(version.page());
        }
    }

    /// The notice waits until there is no recording, save window or other notice.
    fn announce(&mut self, target: &Target) {
        let busy = self.recording.is_some() || self.toast.is_some() || self.main.as_ref().is_some_and(|p| p.view == View::Save);
        let Some(version) = update::to_announce(self.newer, &self.settings, busy) else { return };
        self.show_toast(target, json!({ "state": "update", "title": version.to_string() }));
        if self.toast.is_some() {
            self.remember_announced(Some(version.to_string()));
        }
    }

    /// A new-version notice taken down before the user answered it is shown again later.
    fn forget_announcement(&mut self) {
        if self.toast.as_ref().is_some_and(|(_, n)| n["state"] == "update") {
            self.remember_announced(None);
        }
    }

    fn remember_announced(&mut self, version: Option<String>) {
        self.settings.announced = version;
        let _ = store::save_settings(&self.settings);
    }

    fn open_bar(&mut self, target: &Target) {
        if let Ok(page) = self.new_page(target, View::Bar, json!({})) {
            window::place(&page.window, self.bar_spot(None), window::BAR);
            self.bar = Some((page, false));
        }
    }

    /// `current` is where the bar is now, which is where a free one stays.
    fn bar_spot(&self, current: Option<(f64, f64)>) -> Spot {
        match self.settings.bar_position {
            BarPosition::Top => Spot::Top,
            BarPosition::Bottom => Spot::Bottom,
            BarPosition::Free => current.or(self.settings.bar_at).map_or(Spot::Top, |(x, y)| Spot::At(x, y)),
        }
    }

    fn remember_bar(&mut self) {
        let at = self.bar.as_ref().and_then(|(page, _)| window::position(&page.window));
        if self.settings.bar_position == BarPosition::Free && at.is_some() && at != self.settings.bar_at {
            self.settings.bar_at = at;
            let _ = store::save_settings(&self.settings);
        }
    }

    fn close_bar(&mut self) {
        self.remember_bar();
        self.bar = None;
    }

    // Recording.

    fn toggle(&mut self, target: &Target) {
        if self.recording.is_some() {
            self.stop(target);
        } else {
            self.start(target);
        }
    }

    fn input(&self) -> Input {
        Input { mic: self.settings.mic.clone(), system: self.settings.system_audio }
    }

    fn start(&mut self, target: &Target) {
        if self.main.as_ref().is_some_and(|p| p.view == View::Save) {
            self.close_window(target);
        }
        // Two captures of the same devices at once are not needed: the recording feeds the meters.
        self.monitor = None;
        let now = Local::now();
        let audio = store::new_recording(now);
        match Capture::record(&audio, self.input()) {
            Ok(capture) => {
                self.close_window(target);
                if self.toast.as_ref().is_some_and(|(_, n)| n["state"] == "error" || n["state"] == "update") {
                    self.forget_announcement();
                    self.toast = None;
                }
                self.recording = Some(Recording { capture, audio, started: now, marks: Vec::new() });
                self.refresh_menu();
                self.set_status("Grabando…");
                let _ = self.tray.set_icon(Some(icon::recording()));
                if self.settings.show_bar {
                    self.open_bar(target);
                }
                self.next_tick = Instant::now();
            }
            Err(error) => {
                self.set_status(&error);
                self.show_toast(target, json!({ "state": "error", "title": "No está grabando", "text": format!("No está grabando: {error}") }));
                self.listen();
            }
        }
    }

    fn stop(&mut self, target: &Target) {
        let Some(Recording { capture, audio, started, marks }) = self.recording.take() else { return };
        self.close_bar();
        let result = capture.stop();
        self.refresh_menu();
        show_idle(&self.tray);
        self.tray.set_title(Some(""));
        let heard = result.unwrap_or_else(|error| {
            // What was written before the error is still a valid MP3.
            self.set_status(&error);
            Heard::default()
        });
        self.close_window(target);
        self.set_status("Elige el título de la reunión");
        let title = if self.settings.propose_title { store::default_title(started) } else { String::new() };
        let data = json!({
            "title": title, "when": when(started, Local::now()), "seconds": heard.seconds, "levels": heard.levels,
            "marks": marks, "mic": heard.mic, "system": heard.system,
        });
        self.untitled = Some(Untitled { audio, title, notes: String::new(), marks });
        self.open_main(target, View::Save, data);
    }

    fn toggle_pause(&mut self) {
        if let Some(recording) = &self.recording {
            recording.capture.pause(!recording.capture.paused());
            self.refresh_menu();
            self.set_status(if self.recording.as_ref().is_some_and(|r| r.capture.paused()) { "En pausa" } else { "Grabando…" });
        }
    }

    /// Starts, updates or stops the meters that run without a recording.
    fn listen(&mut self) {
        if !self.monitoring || self.recording.is_some() {
            self.monitor = None;
        } else if let Some(monitor) = &self.monitor {
            monitor.set_input(self.input());
        } else {
            match Capture::monitor(self.input()) {
                Ok(monitor) => self.monitor = Some(monitor),
                Err(error) => self.page_error(Some("mic"), &error),
            }
        }
    }

    /// Does what is due by the clock and says when to wake up again.
    pub fn pulse(&mut self) -> ControlFlow {
        let now = Instant::now();
        let fast = self.recording.is_some() || self.monitor.is_some();
        let lists_mics = self.main.as_ref().is_some_and(|p| matches!(p.view, View::Home | View::Setup));
        if fast && now >= self.next_tick {
            self.tick();
            self.next_tick = now + TICK;
        }
        if lists_mics && now >= self.next_scan {
            let mics = audio::microphones();
            if mics != self.mics {
                self.mics = mics;
                self.send_main(json!({ "type": "mics", "mics": &self.mics }));
            }
            self.next_scan = now + Duration::from_secs(2);
        }
        match (fast, lists_mics) {
            (true, _) => ControlFlow::WaitUntil(self.next_tick),
            (false, true) => ControlFlow::WaitUntil(self.next_scan),
            (false, false) => ControlFlow::Wait,
        }
    }

    fn tick(&mut self) {
        let Some(recording) = &self.recording else {
            if let Some(monitor) = &self.monitor {
                self.send_main(json!({ "type": "levels", "peaks": monitor.peaks() }));
            }
            return;
        };
        let (capture, peaks) = (&recording.capture, recording.capture.peaks());
        let (seconds, paused) = (capture.seconds(), capture.paused());
        let [mic, system] = capture.quiet_seconds();
        let silent = match self.settings.warn_silence {
            true if mic >= SILENCE => Some("mic"),
            true if system >= SILENCE => Some("system"),
            _ => None,
        };
        let marks = recording.marks.len();
        if self.bar.as_ref().is_some_and(|(_, warned)| *warned != silent.is_some()) {
            let spot = self.bar_spot(self.bar.as_ref().and_then(|(page, _)| window::position(&page.window)));
            if let Some((page, warned)) = &mut self.bar {
                *warned = silent.is_some();
                let size = if *warned { window::BAR_WARNING } else { window::BAR };
                page.window.set_inner_size(LogicalSize::new(size.0, size.1));
                window::place(&page.window, spot, size);
            }
        }
        if let Some((page, _)) = &self.bar {
            page.send(json!({ "type": "tick", "seconds": seconds, "peaks": peaks, "paused": paused, "marks": marks, "silent": silent }));
        }
        if self.monitoring {
            self.send_main(json!({ "type": "levels", "peaks": peaks }));
        }
        let text = format!("{:02}:{:02}", seconds / 60, seconds % 60);
        self.tray.set_title(Some(&text));
        let state = if paused { "en pausa" } else { "grabando" };
        let _ = self.tray.set_tooltip(Some(format!("Anotio: {state} {text}")));
    }

    // Settings and access.

    fn set(&mut self, target: &Target, key: &str, value: Value) {
        if key == "startup" {
            if let Some(on) = value.as_bool() {
                self.set_startup(on);
            }
            return;
        }
        self.remember_bar();
        if let Some(new) = self.settings.with(key, value) {
            match store::save_settings(&new) {
                Ok(()) => {
                    let old = std::mem::replace(&mut self.settings, new);
                    self.refresh_menu();
                    if !self.settings.update_notice && self.toast.as_ref().is_some_and(|(_, n)| n["state"] == "update") {
                        self.toast = None;
                    }
                    if let Some(recording) = &self.recording {
                        recording.capture.set_input(self.input());
                        if !self.settings.show_bar {
                            self.close_bar();
                        } else if self.bar.is_none() {
                            self.open_bar(target);
                        } else if old.bar_position != self.settings.bar_position && self.settings.bar_position != BarPosition::Free {
                            if let Some((page, warned)) = &self.bar {
                                window::place(&page.window, self.bar_spot(None), if *warned { window::BAR_WARNING } else { window::BAR });
                            }
                        }
                    }
                    self.listen();
                }
                Err(error) => self.page_error(None, &format!("No se pudo guardar el ajuste: {error}")),
            }
        }
        // Also after a refusal, so that the page shows the truth.
        self.send_settings();
    }

    fn change_shortcut(&mut self, value: String) {
        match shortcut::parse(&value) {
            Some(new) if self.shortcut.change(new) => {
                self.settings.shortcut = value;
                if let Err(error) = store::save_settings(&self.settings) {
                    self.page_error(Some("shortcut"), &format!("No se pudo guardar el atajo: {error}"));
                }
                self.refresh_menu();
            }
            Some(_) => self.page_error(Some("shortcut"), "Otra aplicación ya usa ese atajo. Se mantiene el anterior"),
            None if cfg!(target_os = "macos") => self.page_error(Some("shortcut"), "El atajo necesita Control, Opción o Comando"),
            None => self.page_error(Some("shortcut"), "El atajo necesita Control, Alt o la tecla Windows"),
        }
        self.send_settings();
    }

    fn starts_at_login(&self) -> bool {
        self.launcher.as_ref().is_some_and(|l| l.is_enabled().unwrap_or(false))
    }

    fn set_startup(&mut self, on: bool) {
        let Some(launcher) = &self.launcher else { return };
        if let Err(error) = if on { launcher.enable() } else { launcher.disable() } {
            self.page_error(Some("startup"), &format!("No se pudo cambiar el inicio automático: {error}"));
        }
        self.startup.set_checked(self.starts_at_login());
        self.send_settings();
    }

    fn sign_in(&self, attempt: impl FnOnce() -> Result<Access, SignInError> + Send + 'static) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || drop(proxy.send_event(AppEvent::SignedIn(attempt()))));
    }

    fn signed_in(&mut self, access: Access) {
        let (old_token, old_server, old_auth) = (store::token(), self.settings.server.clone(), self.settings.auth);
        // Deleted first, so that the uploader never pairs a token with another server.
        store::delete_token();
        let new = Settings { server: access.server, user: access.user, auth: access.auth, ..self.settings.clone() };
        if let Err(error) = store::save_settings(&new).map_err(|e| e.to_string()).and_then(|()| {
            self.settings = new;
            store::save_token(&access.token)
        }) {
            self.refresh_menu();
            return self.page_error(None, &error);
        }
        // The previous access is no longer needed. A pasted one is the user's: it is not revoked.
        if let Some(old) = old_token.filter(|old| *old != access.token && old_auth == Auth::Password) {
            std::thread::spawn(move || speakr::logout(&old_server, &old));
        }
        self.refresh_menu();
        self.set_status("Sesión iniciada. Listo para grabar");
        self.quiet = false;
        let _ = self.uploads.send(());
        self.send_main(json!({ "type": "connected", "settings": &self.settings, "shortcutLabel": self.shortcut.label() }));
    }

    fn sign_out(&mut self) {
        if let Some(token) = store::token() {
            if self.settings.auth == Auth::Password {
                let server = self.settings.server.clone();
                std::thread::spawn(move || speakr::logout(&server, &token));
            }
            store::delete_token();
            self.set_status("Sesión cerrada");
        }
        self.refresh_menu();
        self.send_settings();
    }

    fn open_speakr(&mut self, target: &Target) {
        if self.settings.server.is_empty() {
            self.show_setup(target);
        } else {
            let _ = open::that_detached(&self.settings.server);
        }
    }

    fn upload(&mut self, event: Upload, target: &Target) {
        match event {
            Upload::Progress { title, percent } => {
                self.set_status(&format!("Subiendo «{title}»…"));
                if !self.quiet {
                    self.show_toast(target, json!({ "state": "uploading", "title": title, "percent": percent }));
                }
            }
            Upload::Done { title } => {
                self.quiet = false;
                self.set_status(&format!("Subida: «{title}»"));
                self.show_toast(target, json!({ "state": "transcribing", "title": title }));
                self.send_status();
            }
            Upload::Offline { title, reason } => {
                self.set_status(&format!("Pendiente, se reintentará: {reason}"));
                if !std::mem::replace(&mut self.quiet, true) {
                    self.show_toast(target, json!({ "state": "offline", "title": title }));
                }
                self.send_status();
            }
            Upload::Rejected { title, reason } => {
                self.set_status(&format!("Speakr no aceptó «{title}»: {reason}"));
                self.show_toast(target, json!({ "state": "rejected", "title": title, "text": reason }));
                self.send_status();
            }
            Upload::SignedOut { title, waiting, token } => {
                // Unless the user has signed in again in the meantime.
                if token.is_some() && token == store::token() {
                    store::delete_token();
                    self.refresh_menu();
                    self.send_settings();
                }
                self.set_status(&format!("Inicia sesión para subir {waiting} grabación(es)"));
                if !std::mem::replace(&mut self.quiet, true) {
                    self.show_toast(target, json!({ "state": "signedout", "title": title, "text": "La grabación está a salvo en este computador." }));
                }
            }
        }
    }

    // What the pages and the menu are told.

    fn send_main(&self, event: Value) {
        if let Some(page) = &self.main {
            page.send(event);
        }
    }

    fn send_settings(&self) {
        self.send_main(json!({
            "type": "settings", "settings": &self.settings, "signedIn": store::token().is_some(),
            "startup": self.starts_at_login(), "shortcutLabel": self.shortcut.label(), "newer": self.offered().map(|v| v.to_string()),
        }));
    }

    fn send_status(&self) {
        if self.main.as_ref().is_some_and(|p| p.view == View::Home) {
            let (pending, rejected) = store::counts(&store::recordings_dir());
            self.send_main(json!({ "type": "status", "pending": pending, "rejected": rejected, "recording": self.recording.is_some() }));
        }
    }

    fn page_error(&self, field: Option<&str>, text: &str) {
        let mut event = json!({ "type": "error", "text": text });
        if let Some(field) = field {
            event["field"] = json!(field);
        }
        self.send_main(event);
    }

    fn refresh_menu(&self) {
        let keys = self.shortcut.label();
        let verb = if self.recording.is_some() { "Detener" } else { "Grabar" };
        self.toggle.set_text(format!("{verb}  ({keys})"));
        let paused = self.recording.as_ref().is_some_and(|r| r.capture.paused());
        self.pause.set_text(if paused { "Reanudar" } else { "Pausar" });
        self.pause.set_enabled(self.recording.is_some());
        self.account.set_text(match store::token() {
            Some(_) if self.settings.auth == Auth::Token => "Cerrar sesión (Token de API)".to_owned(),
            Some(_) => format!("Cerrar sesión ({})", self.settings.user),
            None => "Iniciar sesión…".to_owned(),
        });
        if self.recording.is_none() {
            let _ = self.tray.set_tooltip(Some(format!("Anotio: {keys} para grabar")));
        }
        // A menu item cannot be hidden: it is taken out and put back above the last separator.
        let _ = self.menu.remove(&self.download);
        if let Some(version) = self.offered() {
            self.download.set_text(format!("Descargar la versión {version}"));
            let _ = self.menu.insert(&self.download, 10);
        }
    }

    fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }
}

fn toast_event(notice: &Value) -> Value {
    let mut event = notice.clone();
    event["type"] = json!("toast");
    event
}

/// "hoy a las 10:02 a. m.", or the date when the recording did not start today.
fn when(started: DateTime<Local>, now: DateTime<Local>) -> String {
    let day = if started.date_naive() == now.date_naive() { "hoy".to_owned() } else { started.format("%d/%m/%Y").to_string() };
    let (afternoon, hour) = started.hour12();
    let article = if hour == 1 { "a la" } else { "a las" };
    let half = if afternoon { "p. m." } else { "a. m." };
    format!("{day} {article} {hour}:{:02} {half}", started.minute())
}

/// Start at login. It opens without a window, unlike opening the app by hand.
fn autostart() -> Option<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_string_lossy();
    let launcher = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Anotio")
        .set_app_path(&exe)
        .set_args(&["--background"])
        .build()
        .ok()?;
    // An entry written by version 0.1 has no --background. On macOS only this same copy rewrites it.
    let outdated = cfg!(windows) || std::env::var_os("HOME")
        .and_then(|home| std::fs::read_to_string(PathBuf::from(home).join("Library/LaunchAgents/Anotio.plist")).ok())
        .is_some_and(|entry| entry.contains(&*exe) && !entry.contains("--background"));
    if outdated && launcher.is_enabled().unwrap_or(false) {
        let _ = launcher.enable();
    }
    Some(launcher)
}

fn show_idle(tray: &TrayIcon) {
    #[cfg(target_os = "macos")]
    let _ = tray.set_icon_templated(Some(icon::idle()));
    #[cfg(not(target_os = "macos"))]
    let _ = tray.set_icon(Some(icon::idle()));
}

/// Without an Edit menu, macOS does not deliver Cmd+V and Cmd+C to the text fields.
#[cfg(target_os = "macos")]
fn install_edit_menu() {
    use tray_icon::menu::Submenu;
    let edit = Submenu::new("Edición", true);
    let _ = edit.append_items(&[&PredefinedMenuItem::undo(None), &PredefinedMenuItem::cut(None), &PredefinedMenuItem::copy(None), &PredefinedMenuItem::paste(None), &PredefinedMenuItem::select_all(None)]);
    let bar = Menu::new();
    let _ = bar.append_items(&[&Submenu::new("Anotio", true), &edit]);
    bar.init_for_nsapp();
    std::mem::forget(bar);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_start_of_a_recording_reads_as_a_spanish_time() {
        let at = |day, hour, minute| Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap();
        assert_eq!(when(at(29, 10, 2), at(29, 11, 0)), "hoy a las 10:02 a. m.");
        assert_eq!(when(at(29, 13, 5), at(29, 14, 0)), "hoy a la 1:05 p. m.");
        assert_eq!(when(at(28, 0, 30), at(29, 1, 0)), "28/12/2026 a las 12:30 a. m.");
    }

    #[test]
    fn only_well_formed_messages_of_the_page_are_read() {
        let read = |text| serde_json::from_str::<PageMessage>(text).is_ok();
        for good in [r#"{"type":"signout"}"#, r#"{"type":"set","key":"mic","value":null}"#, r#"{"type":"save","title":"t","notes":"n"}"#, r#"{"type":"capture","on":true}"#, r#"{"type":"close"}"#] {
            assert!(read(good), "{good}");
        }
        for bad in ["", "{}", r#"{"type":"nope"}"#, r#"{"type":"login","server":"s"}"#] {
            assert!(!read(bad), "{bad}");
        }
    }
}
