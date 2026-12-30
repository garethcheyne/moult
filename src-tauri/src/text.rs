//! How large everything in Moult's windows is.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, WebviewWindow};

use crate::{save, settings};

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", from = "String")]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl From<String> for TextSize {
    /// A size this version doesn't know is medium, so it can't make the settings unreadable.
    fn from(name: String) -> Self {
        match name.as_str() {
            "small" => Self::Small,
            "large" => Self::Large,
            "extra-large" => Self::ExtraLarge,
            _ => Self::Medium,
        }
    }
}

impl TextSize {
    pub fn zoom(self) -> f64 {
        match self {
            Self::Small => 0.9,
            Self::Medium => 1.0,
            Self::Large => 1.15,
            Self::ExtraLarge => 1.3,
        }
    }
}

/// Gives a new window the chosen size.
pub fn fit(app: &AppHandle, window: &WebviewWindow) {
    let _ = window.set_zoom(settings(app).text.zoom());
}

#[tauri::command(async)]
pub fn text_size(app: AppHandle) -> TextSize {
    settings(&app).text
}

#[tauri::command(async)]
pub fn set_text_size(app: AppHandle, window: WebviewWindow, size: TextSize) -> Result<(), String> {
    save(&app, |s| s.text = size)?;
    window.set_zoom(size.zoom()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_interface_and_unknown_ones_are_medium() {
        let read = |s: &str| serde_json::from_str::<TextSize>(s).unwrap();
        assert_eq!(read(r#""small""#), TextSize::Small);
        assert_eq!(read(r#""medium""#), TextSize::Medium);
        assert_eq!(read(r#""large""#), TextSize::Large);
        assert_eq!(read(r#""extra-large""#), TextSize::ExtraLarge);
        assert_eq!(read(r#""huge""#), TextSize::Medium);
        assert_eq!(serde_json::to_string(&TextSize::Medium).unwrap(), r#""medium""#);
    }
}
