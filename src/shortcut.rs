//! The global shortcut: what is accepted, how it is written and when it is registered.

use global_hotkey::hotkey::{HotKey, Modifiers};
use global_hotkey::GlobalHotKeyManager;

pub const DEFAULT: &str = "Control+Alt+KeyR";

/// Without Control, Alt or Super the shortcut would take a key the user types with.
pub fn parse(text: &str) -> Option<HotKey> {
    let hotkey: HotKey = text.parse().ok()?;
    hotkey.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META).then_some(hotkey)
}

/// "⌃⌥R" on macOS, "Ctrl+Alt+R" on Windows.
pub fn label(hotkey: HotKey, mac: bool) -> String {
    let code = hotkey.key.to_string();
    let key = match code.as_str() {
        "Space" => "Espacio",
        "Enter" => "Intro",
        "ArrowUp" => "↑",
        "ArrowDown" => "↓",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "Comma" => ",",
        "Period" => ".",
        "Minus" => "-",
        "Equal" => "=",
        "Slash" => "/",
        other => other.strip_prefix("Key").or_else(|| other.strip_prefix("Digit")).unwrap_or(other),
    };
    let names = [
        (Modifiers::CONTROL, "⌃", "Ctrl+"),
        (Modifiers::ALT, "⌥", "Alt+"),
        (Modifiers::SHIFT, "⇧", "Shift+"),
        (Modifiers::META, "⌘", "Win+"),
    ];
    let held: String = names.iter().filter(|(m, ..)| hotkey.mods.contains(*m)).map(|(_, apple, other)| if mac { *apple } else { *other }).collect();
    held + key
}

/// The one registered shortcut. It is suspended while the page reads the keys of a new one.
pub struct Shortcut {
    manager: Option<GlobalHotKeyManager>,
    hotkey: HotKey,
    registered: bool,
    suspended: bool,
}

impl Shortcut {
    /// Must be created once the event loop runs, or macOS gives no events.
    pub fn new(text: &str) -> Self {
        let hotkey = parse(text).or_else(|| parse(DEFAULT)).expect("default shortcut");
        let manager = GlobalHotKeyManager::new().ok();
        let registered = manager.as_ref().is_some_and(|m| m.register(hotkey).is_ok());
        Self { manager, hotkey, registered, suspended: false }
    }

    /// False when another application has the current shortcut.
    pub fn works(&self) -> bool {
        self.registered || self.suspended
    }

    pub fn label(&self) -> String {
        label(self.hotkey, cfg!(target_os = "macos"))
    }

    /// Registers the new one before dropping the old one: when it is refused the old one stays.
    pub fn change(&mut self, new: HotKey) -> bool {
        let Some(manager) = &self.manager else { return false };
        if !(self.registered && new == self.hotkey) {
            if manager.register(new).is_err() {
                return false;
            }
            if self.registered {
                let _ = manager.unregister(self.hotkey);
            }
            (self.hotkey, self.registered) = (new, true);
        }
        if self.suspended {
            self.suspend(true);
        }
        true
    }

    pub fn suspend(&mut self, on: bool) {
        self.suspended = on;
        let Some(manager) = &self.manager else { return };
        if on && self.registered {
            let _ = manager.unregister(self.hotkey);
            self.registered = false;
        } else if !on && !self.registered {
            self.registered = manager.register(self.hotkey).is_ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_needs_control_alt_or_super() {
        for good in ["Control+Alt+KeyR", "Alt+F5", "Super+Shift+Digit1", "Control+Space"] {
            assert!(parse(good).is_some(), "{good}");
        }
        for bad in ["KeyR", "Shift+KeyR", "Control+Alt", "Control+Nope", ""] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_label_uses_the_key_names_of_each_system() {
        let label = |text, mac| label(parse(text).unwrap(), mac);
        assert_eq!(label(DEFAULT, true), "⌃⌥R");
        assert_eq!(label(DEFAULT, false), "Ctrl+Alt+R");
        assert_eq!(label("Super+Shift+Digit1", true), "⇧⌘1");
        assert_eq!(label("Super+Shift+Digit1", false), "Shift+Win+1");
        assert_eq!(label("Control+Space", false), "Ctrl+Espacio");
        assert_eq!(label("Alt+ArrowUp", true), "⌥↑");
    }
}
