//! Your choices, in `%APPDATA%\rustymeter\settings.json`. What the file leaves out or gets wrong has its usual value, so an older or
//! newer version can read it too.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

/// Builds an enum whose values are chosen one after the other with a click.
macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $first:ident $(, $other:ident)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first $(, $other)* }
        impl $name {
            pub const ALL: &[$name] = &[$name::$first $(, $name::$other)*];
            pub fn next(self) -> $name {
                let at = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
                Self::ALL[(at + 1) % Self::ALL.len()]
            }
        }
    };
}

choice!(
    /// What the capsule says.
    Shows { Cost, Limit, Tokens }
);
choice!(
    /// Where in the Dock it stands.
    Place { Auto, Clock, Start }
);
choice!(
    /// What happens when the Dock has no room for it.
    NoRoom { Tray, Above }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    /// A file, a folder, a program or an https address.
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "or_usual")]
    pub shows: Shows,
    #[serde(deserialize_with = "or_usual")]
    pub place: Place,
    #[serde(deserialize_with = "or_usual")]
    pub no_room: NoRoom,
    /// Always the small capsule.
    #[serde(deserialize_with = "or_usual")]
    pub small: bool,
    /// Dollars a day after which the capsule changes its colour. 0 is off.
    #[serde(deserialize_with = "or_usual")]
    pub budget: u32,
    /// Ctrl+Alt+U opens the panel.
    #[serde(deserialize_with = "or_usual")]
    pub hotkey: bool,
    /// A language's code, or empty for the one rustyfiles speaks.
    #[serde(deserialize_with = "or_usual")]
    pub language: String,
    /// Asks Claude Code and Codex for the plan's limits. Off until you turn it on, because the tools go online for it.
    #[serde(deserialize_with = "or_usual")]
    pub live_claude: bool,
    #[serde(deserialize_with = "or_usual")]
    pub live_codex: bool,
    /// The accounts page was shown on the first start.
    #[serde(deserialize_with = "or_usual")]
    pub welcomed: bool,
    #[serde(deserialize_with = "or_usual")]
    pub shortcuts: Vec<Shortcut>,
}

/// One wrong value in the file does not cost the others.
fn or_usual<'de, D: Deserializer<'de>, T: Default + serde::de::DeserializeOwned>(d: D) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

pub const BUDGETS: [u32; 6] = [0, 5, 10, 20, 50, 100];
pub const MOST_SHORTCUTS: usize = 8;

impl Settings {
    pub fn next_budget(&self) -> u32 {
        BUDGETS.into_iter().find(|b| *b > self.budget).unwrap_or(0)
    }

    pub fn parse(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
        s.shortcuts.retain(|c| usable(&c.target));
        s.shortcuts.truncate(MOST_SHORTCUTS);
        s
    }

    pub fn load(file: &Path) -> Settings {
        std::fs::read_to_string(file).map_or_else(|_| Settings::default(), |t| Settings::parse(&t))
    }

    /// Written beside the old file and then put in its place, so a crash leaves one of the two whole.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("json.tmp");
        std::fs::write(&new, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&new, file)
    }

    /// `false` when the target cannot be a shortcut, is one already, or there are enough.
    pub fn add_shortcut(&mut self, target: &str) -> bool {
        let target = target.trim();
        if !usable(target) || self.shortcuts.len() >= MOST_SHORTCUTS || self.shortcuts.iter().any(|s| s.target.eq_ignore_ascii_case(target)) {
            return false;
        }
        self.shortcuts.push(Shortcut { name: name_of(target), target: target.into() });
        true
    }
}

/// The folder with this program's own files.
pub fn folder() -> Option<PathBuf> {
    let base = std::env::var_os("RUSTYFILES_CONFIG_DIR").or_else(|| std::env::var_os("APPDATA"))?;
    Some(PathBuf::from(base).join("rustymeter"))
}

/// Whether a shortcut may open this: a whole path on this PC or an https address. Other schemes can start programs with arguments.
fn usable(target: &str) -> bool {
    if target.len() > 2000 || target.chars().any(char::is_control) {
        return false;
    }
    match target.strip_prefix("https://") {
        Some(rest) => rest.starts_with(|c: char| c.is_alphanumeric()) && !rest.contains(char::is_whitespace),
        None => {
            let b = target.as_bytes();
            (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')) || (target.starts_with("\\\\") && b.len() > 4)
        }
    }
}

fn name_of(target: &str) -> String {
    if let Some(rest) = target.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        return host.strip_prefix("www.").unwrap_or(host).to_string();
    }
    let last = target.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(target);
    let short = [".lnk", ".exe", ".url"].iter().find_map(|e| last.len().checked_sub(e.len()).filter(|n| last.is_char_boundary(*n) && last[*n..].eq_ignore_ascii_case(e)).map(|n| &last[..n]));
    short.filter(|s| !s.is_empty()).unwrap_or(last).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_value_costs_only_itself() {
        let s = Settings::parse("\u{feff}{\"shows\":\"limit\",\"place\":\"moon\",\"budget\":\"many\",\"small\":true,\"new\":1,\"shortcuts\":[{\"name\":\"a\",\"target\":\"C:\\\\a\"},{\"name\":\"b\",\"target\":\"calc:\"}]}");
        assert_eq!((s.shows, s.place, s.budget, s.small), (Shows::Limit, Place::Auto, 0, true));
        assert_eq!(s.shortcuts.len(), 1, "a target that may not be opened is dropped");
        assert_eq!(Settings::parse("oops"), Settings::default());
    }

    #[test]
    fn it_is_the_same_after_saving_and_loading() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("deep").join("settings.json");
        let mut s = Settings { shows: Shows::Tokens, budget: 20, no_room: NoRoom::Above, language: "de".into(), ..Default::default() };
        assert!(s.add_shortcut(r"C:\Code"));
        s.save(&file).unwrap();
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "no half file is left");
        assert_eq!(Settings::load(&folder.path().join("none.json")), Settings::default());
    }

    #[test]
    fn a_shortcut_is_a_path_or_an_https_address() {
        for good in ["https://claude.ai/settings/usage", r"C:\Code\a b", r"\\server\share", "D:/x"] {
            assert!(usable(good), "{good}");
        }
        for bad in ["", "http://a.b", "https://", "https:// a", "https://a.b/ --x", "javascript:x", "ms-settings:", r"..\x", "C:", "notepad.exe", "C:\\a\nb"] {
            assert!(!usable(bad), "{bad}");
        }
        assert_eq!((name_of("https://www.claude.ai/x"), name_of(r"C:\Apps\Code.LNK"), name_of(r"C:\Work\api\"), name_of(r"C:\")), ("claude.ai".into(), "Code".into(), "api".into(), "C:".into()));
    }

    #[test]
    fn shortcuts_are_not_doubled_and_have_an_end() {
        let mut s = Settings::default();
        assert!(s.add_shortcut("C:\\A") && !s.add_shortcut("c:\\a"));
        (0..20).for_each(|i| _ = s.add_shortcut(&format!("C:\\{i}")));
        assert_eq!(s.shortcuts.len(), MOST_SHORTCUTS);
    }

    #[test]
    fn choices_go_round() {
        assert_eq!(Shows::Tokens.next(), Shows::Cost);
        let mut s = Settings::default();
        let all: Vec<u32> = (0..6).map(|_| { s.budget = s.next_budget(); s.budget }).collect();
        assert_eq!(all, [5, 10, 20, 50, 100, 0]);
    }
}
