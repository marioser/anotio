#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Anotio: a tray recorder. A shortcut starts and stops; the audio goes to Speakr, which writes the notes.

mod app;
mod audio;
mod icon;
mod shortcut;
mod speakr;
mod store;
mod update;
mod upload;
mod window;

use app::{App, AppEvent};
use audio::{Capture, Heard, Input};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use std::path::PathBuf;
use std::time::Duration;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::MenuEvent;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "--probe") {
        return probe(&args);
    }
    // Started at login: only the tray icon.
    let background = args.iter().any(|a| a == "--background");

    // One instance per data folder: a second one would take the recording in progress for a leftover of a crash.
    let data = store::data_dir();
    let instance = store::Instance::take(&data);
    let show = data.join("show");
    if let store::Instance::Second = instance {
        // Opened by hand: ask the running one to show itself.
        if !background {
            let _ = std::fs::write(show, b"");
        }
        return;
    }

    // By default WebView2 writes next to the .exe, which fails under Program Files.
    #[cfg(windows)]
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", store::data_dir().join("webview"));

    #[allow(unused_mut)]
    let mut events = EventLoopBuilder::<AppEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        events.set_activation_policy(ActivationPolicy::Accessory);
    }

    let proxy = events.create_proxy();
    let to_loop = proxy.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            let _ = to_loop.send_event(AppEvent::Toggle);
        }
    }));
    let to_loop = proxy.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = to_loop.send_event(AppEvent::Menu(e.id.0));
    })));

    // What a second instance asks for. A request nobody read is old news.
    let _ = std::fs::remove_file(&show);
    let to_loop = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(500));
        if std::fs::remove_file(&show).is_ok() {
            let _ = to_loop.send_event(AppEvent::Menu("home".into()));
        }
    });

    let mut app: Option<App> = None;
    events.run(move |event, target, flow| {
        if let Event::NewEvents(StartCause::Init) = event {
            let mut started = App::new(proxy.clone(), &instance);
            if !background {
                started.launched(target);
            }
            app = Some(started);
        }
        let Some(app) = &mut app else { return };
        match event {
            // Opening the app again while it runs (macOS).
            Event::Reopen { .. } => app.show_home(target, "cuenta"),
            Event::UserEvent(event) => {
                if app.handle(event, target) {
                    *flow = ControlFlow::Exit;
                    return;
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, window_id, .. } => app.close_requested(window_id, target),
            _ => {}
        }
        *flow = app.pulse();
    });
}

/// `anotio --probe SECONDS FILE`: records without the interface and writes what was heard to FILE.txt.
fn probe(args: &[String]) {
    let seconds = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(5);
    let file = PathBuf::from(args.get(3).map_or("probe.mp3", String::as_str));
    let result = Capture::record(&file, Input { mic: None, system: true }).and_then(|capture| {
        std::thread::sleep(Duration::from_secs(seconds));
        capture.stop()
    });
    // The drawing of the levels says nothing in text.
    let result = result.map(|heard| Heard { levels: Vec::new(), ..heard });
    let _ = std::fs::write(file.with_extension("txt"), format!("{result:?}\n"));
}
