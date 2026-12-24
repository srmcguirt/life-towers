//! What the player likes, kept between games in `config/settings.toml`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// When names show on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Names {
    #[default]
    Always,
    /// Only close to the pointer.
    Pointed,
    Never,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How much larger than normal everything on the panels is, in percent.
    pub text: u32,
    /// The camera moves at once instead of gliding.
    pub jump: bool,
    pub names: Names,
    /// Time stops for all news, not only when the player has to decide.
    pub all_news: bool,
    /// Short notes explain things along the way.
    pub notes: bool,
    pub full_screen: bool,
    /// The luck of the last game, to play it again.
    pub last_seed: Option<u64>,
    /// What the player calls the company that owns the others, if they gave it a name.
    pub company: String,
    /// Where this is kept. Nowhere in tests and pictures.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { text: 0, jump: false, names: Names::Always, all_news: false, notes: true, full_screen: false, last_seed: None, company: String::new(), file: None }
    }
}

impl Settings {
    /// Read the file, or start with the usual settings if there is none that can be read.
    pub fn load(file: PathBuf) -> Settings {
        let read = std::fs::read_to_string(&file).ok().and_then(|text| toml::from_str(&text).map_err(|e| eprintln!("{} was not understood: {e}", file.display())).ok());
        Settings { file: Some(file), ..read.unwrap_or_default() }
    }

    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let text = toml::to_string(self).expect("settings can be written");
        if let Err(e) = std::fs::write(file, text) {
            eprintln!("Could not keep the settings: {e}");
        }
    }

    /// How much to enlarge the panels, as far as the window has room for them.
    pub fn zoom(&self, window: [f32; 2]) -> f32 {
        let room = (window[0] / 1100.0).min(window[1] / 640.0);
        (1.0 + self.text.min(50) as f32 / 100.0).min(room).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were_kept() {
        let file = std::env::temp_dir().join(format!("life-towers-settings-{}.toml", std::process::id()));
        let mine = Settings { text: 15, names: Names::Pointed, notes: false, last_seed: Some(7), company: "Oak & Sons".into(), ..Settings::load(file.clone()) };
        mine.save();
        assert_eq!(Settings::load(file.clone()), mine);
        std::fs::write(&file, "text = \"huge\"").unwrap();
        assert_eq!(Settings::load(file.clone()), Settings { file: Some(file.clone()), ..Default::default() });
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn larger_text_never_pushes_the_dock_out_of_the_window() {
        let largest = Settings { text: 30, ..Default::default() };
        assert_eq!(largest.zoom([1560.0, 960.0]), 1.3);
        assert_eq!(largest.zoom([1210.0, 960.0]), 1.1);
        assert_eq!(largest.zoom([1100.0, 640.0]), 1.0);
    }
}
