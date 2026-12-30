//! The settings. A click on a value goes to the next one.

use rustymeter::lang::Lang;
use rustymeter::settings::{NoRoom, Place, Shows};
use windows::core::Result;

use super::super::canvas::{Align, Area};
use super::ui::Ui;
use super::{Choice, HEIGHT, Hit, INNER, PAD, Page, RIGHT, TOP};

const ROW: f32 = 38.0;

enum Value {
    Text(String),
    Switch(bool),
}

pub fn draw(ui: &Ui, page: &Page) -> Result<()> {
    let (p, l, s) = (ui.p(), ui.lang, page.settings);
    let text = |t: &str| Value::Text(t.into());
    let language = match Lang::ALL.iter().find(|x| x.1 == s.language) {
        Some((_, _, name)) => text(name),
        None => text(l.t("As in rustyfiles")),
    };
    let lines = [
        (l.t("Capsule shows"), Choice::Shows, text(match s.shows {
            Shows::Cost => l.t("Cost today"),
            Shows::Limit => l.t("Plan limit"),
            Shows::Tokens => l.t("Tokens today"),
        })),
        (l.t("Place in the Dock"), Choice::Place, text(match s.place {
            Place::Auto => l.t("Where there is room"),
            Place::Clock => l.t("By the clock"),
            Place::Start => l.t("By Start"),
        })),
        (l.t("When the Dock is full"), Choice::NoRoom, text(match s.no_room {
            NoRoom::Tray => l.t("Wait in the tray"),
            NoRoom::Above => l.t("Go above the Dock"),
        })),
        (l.t("Always small"), Choice::Small, Value::Switch(s.small)),
        (l.t("Daily budget"), Choice::Budget, if s.budget == 0 { text(l.t("Off")) } else { Value::Text(format!("${}", s.budget)) }),
        (if page.hotkey_taken { l.t("Another program uses Ctrl+Alt+U") } else { l.t("Open with Ctrl+Alt+U") }, Choice::Hotkey, Value::Switch(s.hotkey)),
        (l.t("Start with Windows"), Choice::Autostart, Value::Switch(page.autostart)),
        (l.t("Language"), Choice::Language, language),
    ];
    for (i, (name, choice, value)) in lines.into_iter().enumerate() {
        let y = TOP + i as f32 * ROW;
        let beside = match &value {
            Value::Text(t) => ui.width(t, 12.0, true) + 34.0,
            Value::Switch(_) => 50.0,
        };
        ui.text(name, Area(PAD, y, INNER - beside, ROW), 12.5, false, Align::Left, p.text)?;
        match value {
            Value::Text(t) => ui.button(RIGHT, y + (ROW - 26.0) / 2.0, &t, false, Hit::Choice(choice)).map(drop)?,
            Value::Switch(on) => ui.toggle(RIGHT, y + (ROW - 18.0) / 2.0, on, Hit::Choice(choice))?,
        }
        if i > 0 {
            ui.fill(Area(PAD, y, INNER, 1.0), 0.0, p.border)?;
        }
    }
    let version = concat!("rustymeter ", env!("CARGO_PKG_VERSION"));
    ui.text(version, Area(PAD, HEIGHT - 25.0, INNER, 15.0), 11.0, false, Align::Left, p.third)
}

const _: () = assert!(TOP + 8.0 * ROW <= HEIGHT - 26.0);
