//! The windows: each one shows ui.html with its own view. The frameless ones float over everything.

use crate::app::AppEvent;
use serde_json::{json, Value};
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::monitor::MonitorHandle;
use tao::window::{Window, WindowBuilder};
use wry::{PageLoadEvent, WebView, WebViewBuilder};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Home,
    Setup,
    Save,
    Bar,
    Toast,
}

pub const BAR: (f64, f64) = (600.0, 64.0);
pub const BAR_WARNING: (f64, f64) = (600.0, 121.0);
pub const TOAST: (f64, f64) = (420.0, 132.0);

impl View {
    fn name(self) -> &'static str {
        match self {
            View::Home => "home",
            View::Setup => "setup",
            View::Save => "save",
            View::Bar => "bar",
            View::Toast => "toast",
        }
    }

    fn title(self) -> &'static str {
        match self {
            View::Setup => "Configuración de Anotio",
            View::Save => "Guardar reunión",
            _ => "Anotio",
        }
    }

    fn size(self) -> (f64, f64) {
        match self {
            View::Home => (820.0, 600.0),
            View::Setup => (460.0, 640.0),
            View::Save => (480.0, 620.0),
            View::Bar => BAR,
            View::Toast => TOAST,
        }
    }

    /// The bar and the toast have no frame and never take the keyboard from the meeting.
    fn floating(self) -> bool {
        matches!(self, View::Bar | View::Toast)
    }
}

pub struct Page {
    pub view: View,
    // Declared first: the webview has to be dropped before its window.
    web: WebView,
    pub window: Window,
}

impl Page {
    pub fn open(target: &EventLoopWindowTarget<AppEvent>, proxy: &EventLoopProxy<AppEvent>, view: View, mut data: Value) -> Result<Self, String> {
        let (width, height) = view.size();
        let mut window = WindowBuilder::new()
            .with_title(view.title())
            .with_inner_size(LogicalSize::new(width, height))
            .with_resizable(false)
            .with_always_on_top(view.floating() || view == View::Save);
        if view.floating() {
            window = window
                .with_decorations(false)
                .with_transparent(true)
                .with_focused(false)
                .with_focusable(false)
                .with_visible_on_all_workspaces(true);
        }
        #[cfg(windows)]
        {
            use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
            // Resource 1 of the .exe, put there by the packaging script.
            window = window.with_window_icon(tao::window::Icon::from_resource(1, None).ok());
            if view.floating() {
                window = window.with_undecorated_shadow(false).with_skip_taskbar(true);
            }
        }
        let window = window.build(target).map_err(|e| e.to_string())?;

        data["view"] = json!(view.name());
        data["platform"] = json!(if cfg!(target_os = "macos") { "macos" } else { "windows" });
        let (ipc, loaded) = (proxy.clone(), proxy.clone());
        let web = WebViewBuilder::new()
            .with_accept_first_mouse(true)
            .with_transparent(view.floating())
            .with_initialization_script(format!("window.anotio = {data};"))
            .with_html(include_str!("ui.html"))
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .with_ipc_handler(move |request| drop(ipc.send_event(AppEvent::Page(view, request.into_body()))))
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    let _ = loaded.send_event(AppEvent::Loaded(view));
                }
            })
            .build(&window)
            .map_err(|e| e.to_string())?;
        Ok(Self { view, web, window })
    }

    pub fn send(&self, event: Value) {
        let _ = self.web.evaluate_script(&format!("window.anotioEvent && window.anotioEvent({event})"));
    }

    pub fn focus(&self) {
        self.window.set_minimized(false);
        self.window.set_focus();
        let _ = self.web.focus();
    }
}

/// Positions and monitors in the system's global units: points on macOS, pixels on Windows.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// Global units in one logical pixel.
    unit: f64,
}

#[derive(Clone, Copy)]
pub enum Spot {
    Top,
    Bottom,
    TopRight,
    At(f64, f64),
}

fn screen(monitor: MonitorHandle) -> Screen {
    let scale = monitor.scale_factor();
    let (per_point, unit) = if cfg!(target_os = "macos") { (scale, 1.0) } else { (1.0, scale) };
    let (position, size) = (monitor.position(), monitor.size());
    Screen { x: position.x as f64 / per_point, y: position.y as f64 / per_point, width: size.width as f64 / per_point, height: size.height as f64 / per_point, unit }
}

/// Where a window of `size` logical pixels goes. `screens` starts with the monitor it is on.
fn spot_position(spot: Spot, size: (f64, f64), screens: &[Screen]) -> Option<(f64, f64)> {
    let current = *screens.first()?;
    let (width, height) = (size.0 * current.unit, size.1 * current.unit);
    Some(match spot {
        Spot::Top => (current.x + (current.width - width) / 2.0, current.y + 48.0 * current.unit),
        // The margin clears the Dock and the taskbar.
        Spot::Bottom => (current.x + (current.width - width) / 2.0, current.y + current.height - height - 80.0 * current.unit),
        Spot::TopRight => (current.x + current.width - width - 16.0 * current.unit, current.y + 48.0 * current.unit),
        Spot::At(x, y) => {
            let holds = |s: &&Screen| (s.x..s.x + s.width).contains(&(x + width / 2.0)) && (s.y..s.y + s.height).contains(&(y + height / 2.0));
            let on = screens.iter().find(holds).unwrap_or(&current);
            let (width, height) = (size.0 * on.unit, size.1 * on.unit);
            (x.min(on.x + on.width - width).max(on.x), y.min(on.y + on.height - height).max(on.y))
        }
    })
}

pub fn position(window: &Window) -> Option<(f64, f64)> {
    let at = window.outer_position().ok()?;
    let per_point = if cfg!(target_os = "macos") { window.scale_factor() } else { 1.0 };
    Some((at.x as f64 / per_point, at.y as f64 / per_point))
}

pub fn place(window: &Window, spot: Spot, size: (f64, f64)) {
    let current = window.current_monitor().or_else(|| window.primary_monitor());
    let screens: Vec<Screen> = current.into_iter().chain(window.available_monitors()).map(screen).collect();
    let Some((x, y)) = spot_position(spot, size, &screens) else { return };
    if cfg!(target_os = "macos") {
        window.set_outer_position(LogicalPosition::new(x, y));
    } else {
        window.set_outer_position(PhysicalPosition::new(x, y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remembered_place_outside_every_monitor_comes_back_into_sight() {
        let screens = [
            Screen { x: 0.0, y: 0.0, width: 1440.0, height: 900.0, unit: 1.0 },
            Screen { x: 1440.0, y: 0.0, width: 2000.0, height: 1000.0, unit: 1.0 },
        ];
        let at = |x, y| spot_position(Spot::At(x, y), BAR, &screens).unwrap();
        assert_eq!(at(100.0, 200.0), (100.0, 200.0));
        assert_eq!(at(2000.0, 500.0), (2000.0, 500.0));
        assert_eq!(at(9000.0, -50.0), (840.0, 0.0));
        assert_eq!(spot_position(Spot::Top, BAR, &screens), Some((420.0, 48.0)));
    }
}
