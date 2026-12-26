//! The font and theme choice, kept in a small text file for the next start.

use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Font {
    #[default]
    Comic,
    Apple,
    Google,
    Roboto,
    Meta,
    OpenAi,
    Claude,
}

impl Font {
    pub const ALL: [Font; 7] = [
        Font::Comic,
        Font::Apple,
        Font::Google,
        Font::Roboto,
        Font::Meta,
        Font::OpenAi,
        Font::Claude,
    ];

    /// The name in the picker.
    pub fn label(self) -> &'static str {
        match self {
            Font::Comic => "Comic Sans",
            Font::Apple => "Apple",
            Font::Google => "Google Sans",
            Font::Roboto => "Roboto",
            Font::Meta => "Meta",
            Font::OpenAi => "OpenAI",
            Font::Claude => "Claude",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    pub font: Font,
    pub dark: bool,
    /// Where to save. None keeps the choice for this run only.
    pub path: Option<PathBuf>,
}

impl Settings {
    /// Reads the saved choice; anything missing or unknown is the default.
    pub fn load(path: Option<PathBuf>) -> Settings {
        let text = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        let value = |key: &str| {
            text.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == key)
        };
        let font = value("font")
            .and_then(|(_, v)| Font::ALL.into_iter().find(|f| f.label() == v.trim()))
            .unwrap_or_default();
        Settings {
            font,
            dark: value("theme").is_some_and(|(_, v)| v.trim() == "dark"),
            path,
        }
    }

    /// Failing to save only means the choice is not remembered.
    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let theme = if self.dark { "dark" } else { "light" };
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, format!("font={}\ntheme={theme}\n", self.font.label()));
    }

    pub fn default_path() -> Option<PathBuf> {
        Some(folder()?.join("settings.txt"))
    }
}

/// Where this user's EZ-Track files are kept.
pub fn folder() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(folder.join("EZ-Track"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_survive_a_restart() {
        let folder = std::env::temp_dir().join(format!("eztrack-settings-{}", std::process::id()));
        let path = Some(folder.join("settings.txt"));
        assert_eq!(
            Settings::load(path.clone()),
            Settings {
                path: path.clone(),
                ..Settings::default()
            }
        );
        for font in Font::ALL {
            let chosen = Settings {
                font,
                dark: true,
                path: path.clone(),
            };
            chosen.save();
            assert_eq!(Settings::load(path.clone()), chosen);
        }
        std::fs::write(folder.join("settings.txt"), "font=Papyrus\nnonsense").unwrap();
        assert_eq!(Settings::load(path).font, Font::Comic);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
