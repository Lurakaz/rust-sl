//! The entries of the server-specific settings menu.
use serde::{Deserialize, Serialize};

/// One line of the menu, for [`settings::define`](crate::api::settings::define).
///
/// ```
/// use sl_plugin::prelude::*;
///
/// let menu = vec![
///     Setting::header("My plugin"),
///     Setting::keybind(1, "Use ability", 'g').hint("Heals everybody near you."),
///     Setting::buttons(2, "Join messages", "On", "Off"),
/// ];
/// ```
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub id: i32,
    pub label: String,
    pub hint: Option<String>,
    pub kind: SettingKind,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SettingKind {
    Header,
    /// The suggested key, as a Unity `KeyCode`.
    Keybind { key: i32 },
    Dropdown { options: Vec<String> },
    Buttons { a: String, b: String },
    Slider { default: f32, min: f32, max: f32, integer: bool },
    Input { limit: u16 },
    /// A button to press, held for `hold` seconds.
    Button { text: String, hold: f32 },
    Text,
}
impl Setting {
    pub fn new(id: i32, label: impl Into<String>, kind: SettingKind) -> Self {
        Self { id, label: label.into(), hint: None, kind }
    }
    /// The text of the question mark next to the entry.
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        self.hint = Some(text.into());
        self
    }
    pub fn header(label: impl Into<String>) -> Self {
        Self::new(0, label, SettingKind::Header)
    }
    pub fn text(text: impl Into<String>) -> Self {
        Self::new(0, text, SettingKind::Text)
    }
    /// `key` is the key the player starts with: a letter or digit.
    pub fn keybind(id: i32, label: impl Into<String>, key: char) -> Self {
        // The KeyCodes of letters, digits and signs are their ASCII codes.
        let key = if key.is_ascii() { key.to_ascii_lowercase() as i32 } else { 0 };
        Self::new(id, label, SettingKind::Keybind { key })
    }
    pub fn dropdown<T: Into<String>>(id: i32, label: impl Into<String>, options: impl IntoIterator<Item = T>) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        Self::new(id, label, SettingKind::Dropdown { options })
    }
    pub fn buttons(id: i32, label: impl Into<String>, a: impl Into<String>, b: impl Into<String>) -> Self {
        Self::new(id, label, SettingKind::Buttons { a: a.into(), b: b.into() })
    }
    pub fn slider(id: i32, label: impl Into<String>, min: f32, max: f32, default: f32) -> Self {
        Self::new(id, label, SettingKind::Slider { default, min, max, integer: false })
    }
    pub fn input(id: i32, label: impl Into<String>, limit: u16) -> Self {
        Self::new(id, label, SettingKind::Input { limit })
    }
    pub fn button(id: i32, label: impl Into<String>, text: impl Into<String>) -> Self {
        Self::new(id, label, SettingKind::Button { text: text.into(), hold: 0. })
    }
}

/// What a player chose.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SettingAnswer {
    /// Whether the key is down.
    Keybind(bool),
    /// The index of the option.
    Dropdown(u32),
    /// Whether the second button is chosen.
    Buttons(bool),
    /// The value, and whether the player still drags the slider.
    Slider(f32, bool),
    Input(String),
    Pressed,
}
