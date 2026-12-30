//! The panel: four pages under a row of tabs. Each page is a module that draws itself; what a press does is decided in `app/mod.rs`.

pub mod accounts;
mod options;
mod quick;
mod ui;
pub mod usage;

use rustymeter::Tool;
use rustymeter::lang::Lang;
use rustymeter::settings::Settings;
use windows::core::Result;

use super::accounts::Account;
use super::canvas::{Align, Area, Canvas};
use super::look::Look;
use super::Numbers;
use ui::Ui;

/// Lengths at 96 dpi and 100 % text. Everything grows with both.
pub const WIDTH: f32 = 344.0;
pub const HEIGHT: f32 = 404.0;
const PAD: f32 = 16.0;
const INNER: f32 = WIDTH - 2.0 * PAD;
const RIGHT: f32 = PAD + INNER;
/// Where a page begins, below the tabs.
const TOP: f32 = 54.0;

pub const USAGE: usize = 0;
pub const ACCOUNTS: usize = 1;
pub const QUICK: usize = 2;
pub const OPTIONS: usize = 3;

/// A line of the settings page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Shows,
    Place,
    Small,
    NoRoom,
    Budget,
    Hotkey,
    Autostart,
    Language,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Tab(usize),
    Period(usize),
    View(usize),
    Row(usize),
    /// How to make room in the Dock, and back.
    MakeRoom(bool),
    /// Put the capsule above the Dock.
    Above,
    /// Install a tool, or its website where that cannot be done from here.
    Install(Tool),
    Site(Tool),
    SignIn(Tool),
    Live(Tool),
    Again(Tool),
    /// Start a tool in your home folder.
    Start(Tool),
    Page(Tool),
    Shortcut(usize),
    Add,
    /// A recent project: its folder, or its tool in it.
    Folder(usize),
    Resume(usize),
    Choice(Choice),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub tab: usize,
    pub period: usize,
    pub view: usize,
    pub first_row: usize,
    pub make_room: bool,
    pub hover: Option<Hit>,
    /// Where the keyboard is.
    pub focus: Option<Hit>,
}

/// All that a page shows.
pub struct Page<'a> {
    pub numbers: Option<&'a Numbers>,
    pub accounts: &'a [Account; 2],
    pub settings: &'a Settings,
    pub lang: Lang,
    /// The capsule waits in the tray, because the Dock is full.
    pub no_room: bool,
    pub autostart: bool,
    /// The keys were taken by another program.
    pub hotkey_taken: bool,
}

impl State {
    /// A press that only changes what the panel shows. `false` for one that does something else.
    pub fn press(&mut self, hit: Hit) -> bool {
        match hit {
            Hit::Tab(i) => (self.tab, self.make_room) = (i, false),
            Hit::Period(i) => self.period = i,
            Hit::View(i) => self.view = i,
            Hit::MakeRoom(on) => self.make_room = on,
            Hit::Row(_) => return true,
            _ => return false,
        }
        self.first_row = 0;
        true
    }

    pub fn scroll(&mut self, rows: isize, n: &Numbers) {
        let last = usage::rows(self, n).len().saturating_sub(usage::ROWS);
        self.first_row = self.first_row.saturating_add_signed(rows).min(last);
    }

    /// The part after or before the one the keyboard is on. Rows only show something, so they are passed over.
    pub fn step(&mut self, hits: &[(Area, Hit)], back: bool) {
        let all: Vec<Hit> = hits.iter().map(|h| h.1).filter(|h| !matches!(h, Hit::Row(_))).collect();
        let at = self.focus.and_then(|f| all.iter().position(|h| *h == f));
        let next = match (at, back) {
            (None, false) => 0,
            (None, true) => all.len().saturating_sub(1),
            (Some(i), false) => (i + 1) % all.len(),
            (Some(i), true) => (i + all.len() - 1) % all.len(),
        };
        self.focus = all.get(next).copied();
    }
}

/// What lies at a point, given in the panel's own lengths. The part drawn last is on top.
pub fn at(hits: &[(Area, Hit)], x: f32, y: f32) -> Option<Hit> {
    hits.iter().rev().find(|(a, _)| (a.0..a.0 + a.2).contains(&x) && (a.1..a.1 + a.3).contains(&y)).map(|h| h.1)
}

/// Draws the panel and tells where its parts are.
pub fn draw(c: &Canvas, look: &Look, state: &State, page: &Page, unit: f32) -> Result<Vec<(Area, Hit)>> {
    let ui = Ui::new(c, look, page.lang, state, unit);
    let (p, l) = (ui.p(), page.lang);
    let all = Area(0.0, 0.0, WIDTH, HEIGHT);
    ui.fill(all, 14.0, p.back)?;
    ui.outline(all, 14.0, p.border)?;
    ui.switch(Area(PAD, 12.0, INNER, 30.0), &[l.t("Usage"), l.t("Accounts"), l.t("Quick access"), l.t("Settings")], state.tab, Hit::Tab)?;
    match state.tab {
        _ if state.make_room => make_room(&ui)?,
        USAGE => usage::draw(&ui, page)?,
        ACCOUNTS => accounts::draw(&ui, page)?,
        QUICK => quick::draw(&ui, page)?,
        _ => options::draw(&ui, page)?,
    }
    Ok(ui.hits())
}

/// What to change in rustyfiles, by the names its own settings have.
fn make_room(ui: &Ui) -> Result<()> {
    let (p, l) = (ui.p(), ui.lang);
    let mut y = TOP + 4.0;
    y += ui.paragraph(l.t("The Dock has no room for the meter"), Area(PAD, y, INNER, 50.0), 15.0, p.text)? + 8.0;
    y += ui.paragraph(l.t("It waits in the tray until there is room. To make some, open rustyfiles, Settings, Dock, and change one of these:"), Area(PAD, y, INNER, 90.0), 12.0, p.second)? + 10.0;
    for tip in [l.t("Dock size: a little smaller"), l.t("Space between icons: less"), l.t("Hide the Recycle Bin, Hide Downloads: on"), l.t("Every tray icon on the island: off")] {
        ui.fill(Area(PAD + 2.0, y + 6.0, 5.0, 5.0), 2.5, p.accent)?;
        y += ui.paragraph(tip, Area(PAD + 16.0, y, INNER - 16.0, 40.0), 12.5, p.text)? + 7.0;
    }
    ui.paragraph(l.t("Or unpin an app you seldom use."), Area(PAD, y + 3.0, INNER, 40.0), 12.0, p.second)?;
    ui.button(RIGHT, HEIGHT - 42.0, l.t("Show it above the Dock instead"), false, Hit::Above).map(drop)
}

/// A line that says what a page needs to say when it is empty, in the middle.
fn note(ui: &Ui, text: &str, y: f32) -> Result<()> {
    ui.text(text, Area(PAD, y, INNER, 20.0), 12.5, false, Align::Center, ui.p().second)
}

#[cfg(test)]
mod tests;
