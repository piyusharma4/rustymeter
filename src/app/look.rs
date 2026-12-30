//! rustyfiles' look, from the `look.json` it writes for add-ons (docs/addons/look.md there). Colours, accent, font and text size
//! are followed while the program runs. Without the file, Windows' own light or dark is used.

use std::path::PathBuf;
use std::time::SystemTime;

use rustymeter::lang::Lang;
use serde_json::Value;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{PCWSTR, w};

/// Red, green, blue and opacity, 0 to 1.
pub type Color = [f32; 4];

/// The colours of one surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub back: Color,
    pub card: Color,
    pub text: Color,
    pub second: Color,
    pub third: Color,
    pub border: Color,
    pub hover: Color,
    pub accent: Color,
    pub accent_text: Color,
    /// Near the end of a plan or a budget, and at it.
    pub near: Color,
    pub full: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub font: String,
    /// The user's text size, 1 for 100 %.
    pub text: f32,
    /// The language rustyfiles speaks.
    pub lang: Lang,
    pub panel: Palette,
    /// The Dock is light or dark with Windows' taskbar, not with rustyfiles' windows.
    pub capsule: Palette,
}

pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTYFILES_LOOK") {
        return Some(p.into());
    }
    // <root>/rustymeter/<version>/rustymeter.exe
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.ancestors().nth(3)?.join("look.json")));
    beside.filter(|p| p.exists()).or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rustyfiles-addons\look.json")))
}

/// What the look depends on. Cheap to ask, so the file is read again only when this changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp {
    file: Option<SystemTime>,
    apps_light: bool,
    bar_light: bool,
}

impl Look {
    /// For a file that cannot be read when the program starts.
    pub fn plain(stamp: Stamp) -> Look {
        parse(&Value::Null, stamp, &Asked::default())
    }
}

pub fn stamp() -> Stamp {
    let light = |name: PCWSTR| {
        let (mut value, mut size) = (1u32, size_of::<u32>() as u32);
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let asked = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size)) };
        asked.is_err() || value != 0
    };
    let file = path().and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    Stamp { file, apps_light: light(w!("AppsUseLightTheme")), bar_light: light(w!("SystemUsesLightTheme")) }
}

/// `None` when the file is there and cannot be read: the look stays as it is.
pub fn read(stamp: Stamp, asked: &Asked) -> Option<Look> {
    let file = match (stamp.file, path()) {
        (Some(_), Some(p)) => serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?,
        _ => Value::Null,
    };
    Some(parse(&file, stamp, asked))
}

/// The `--theme` and `--lang` rustyfiles starts add-ons with. The file knows better when it is there.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub theme: Option<String>,
    pub lang: Option<String>,
}

fn parse(file: &Value, stamp: Stamp, asked: &Asked) -> Look {
    let asked_lang = asked.lang.as_deref();
    let theme = file["theme"].as_str().or(asked.theme.as_deref().filter(|a| ["light", "dark", "black"].contains(a)));
    let light = theme.map_or(stamp.apps_light, |t| t == "light");
    let mut panel = if light { LIGHT } else { DARK };
    if theme == Some("black") {
        panel.back = [0.0, 0.0, 0.0, 1.0];
    }
    let color = |name: &str| file["colors"][name].as_str().and_then(hex);
    // The window's colour lets a material show through that is not drawn here, so it goes over a solid one.
    if let Some(c) = color("window") {
        panel.back = over(panel.back, c);
    }
    if let Some(c) = color("content") {
        panel.back = over(panel.back, c);
    }
    for (slot, name) in [
        (&mut panel.card, "card"),
        (&mut panel.text, "text"),
        (&mut panel.second, "text_secondary"),
        (&mut panel.third, "text_tertiary"),
        (&mut panel.border, "border"),
        (&mut panel.hover, "hover"),
        (&mut panel.accent, "accent"),
        (&mut panel.accent_text, "accent_text"),
        (&mut panel.full, "danger"),
    ] {
        *slot = color(name).unwrap_or(*slot);
    }
    let mut capsule = if stamp.bar_light { LIGHT } else { DARK };
    // The Dock's own fill where it has no glass.
    capsule.back = if stamp.bar_light { rgb(245, 245, 247) } else { rgb(28, 28, 30) };
    if stamp.bar_light == light {
        capsule.accent = panel.accent;
    }
    Look {
        font: file["font"].as_str().filter(|f| !f.is_empty()).unwrap_or("Segoe UI").to_string(),
        lang: Lang::of(file["language"].as_str().or(asked_lang).unwrap_or_default()),
        text: file["text_percent"].as_f64().unwrap_or(100.0).clamp(80.0, 150.0) as f32 / 100.0,
        panel,
        capsule,
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}
const fn white(a: f32) -> Color {
    [1.0, 1.0, 1.0, a]
}
const fn black(a: f32) -> Color {
    [0.0, 0.0, 0.0, a]
}

const DARK: Palette = Palette {
    back: rgb(32, 32, 32), card: rgb(44, 44, 44), text: white(0.94), second: white(0.70), third: white(0.46), border: white(0.10), hover: white(0.07),
    accent: rgb(96, 205, 255), accent_text: black(0.90), near: rgb(255, 193, 69), full: rgb(255, 153, 164),
};
const LIGHT: Palette = Palette {
    back: rgb(243, 243, 243), card: rgb(255, 255, 255), text: black(0.90), second: black(0.62), third: black(0.45), border: black(0.10), hover: black(0.05),
    accent: rgb(0, 103, 192), accent_text: white(1.0), near: rgb(146, 88, 0), full: rgb(196, 43, 28),
};

/// `top` painted over the solid colour `under`.
fn over(under: Color, top: Color) -> Color {
    let mix = |i: usize| under[i] + (top[i] - under[i]) * top[3];
    [mix(0), mix(1), mix(2), 1.0]
}

/// `#RRGGBB` or `#RRGGBBAA`.
fn hex(s: &str) -> Option<Color> {
    let s = s.strip_prefix('#').filter(|s| s.is_ascii() && (s.len() == 6 || s.len() == 8))?;
    let mut c = [1.0; 4];
    for (i, slot) in c.iter_mut().enumerate().take(s.len() / 2) {
        *slot = f32::from(u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?) / 255.0;
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK_WINDOWS: Stamp = Stamp { file: None, apps_light: false, bar_light: false };

    fn theme(name: &str) -> Asked {
        Asked { theme: Some(name.into()), lang: None }
    }

    #[test]
    fn the_file_decides_and_what_it_leaves_out_has_a_fallback() {
        let file = serde_json::json!({"theme":"light","font":"Inter","language":"de-DE","text_percent":125,"colors":{"accent":"#FF0000","window":"#FFFFFF80","text":"oops"}});
        let l = parse(&file, DARK_WINDOWS, &theme("dark"));
        assert_eq!((l.font.as_str(), l.text, l.panel.accent, l.panel.text), ("Inter", 1.25, [1.0, 0.0, 0.0, 1.0], LIGHT.text));
        assert!(l.panel.back[0] > LIGHT.back[0] && l.panel.back[3] == 1.0);
        assert_eq!(l.lang, Lang::De);
        assert_eq!(l.capsule.text, DARK.text, "the Dock is dark with Windows, whatever rustyfiles' windows are");
        assert_eq!(l.capsule.accent, DARK.accent, "an accent made for light windows can be too dark on it");
    }

    #[test]
    fn without_a_file_the_start_argument_and_then_windows_decide() {
        assert_eq!(parse(&Value::Null, DARK_WINDOWS, &Asked::default()).panel, DARK);
        assert_eq!(parse(&Value::Null, DARK_WINDOWS, &theme("light")).panel, LIGHT);
        assert_eq!(parse(&Value::Null, DARK_WINDOWS, &theme("system")).panel, DARK);
        assert_eq!(parse(&Value::Null, DARK_WINDOWS, &theme("black")).panel.back, black(1.0));
    }

    #[test]
    fn colours_are_read_with_and_without_opacity() {
        assert_eq!(hex("#FF000080"), Some([1.0, 0.0, 0.0, 128.0 / 255.0]));
        assert_eq!((hex("#12"), hex("#GG0000"), hex("112233"), hex("#ééé")), (None, None, None, None));
    }
}
