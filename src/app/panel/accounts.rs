//! Claude and ChatGPT: signing in with the tools' own sign-in, and how much of the plan is used.

use rustymeter::Tool;
use rustymeter::limits::Limit;
use rustymeter::settings::Settings;
use windows::core::Result;

use super::super::accounts::{Account, State, TOOLS, now};
use super::super::canvas::{Align, Area};
use super::super::capsule::{Tone, tone_color};
use super::ui::Ui;
use super::{HEIGHT, Hit, INNER, PAD, Page, RIGHT, TOP};

const CARDS_TOP: f32 = TOP + 50.0;
const CARD: f32 = (HEIGHT - 14.0 - CARDS_TOP - 8.0) / 2.0;

pub const fn live(s: &Settings, tool: Tool) -> bool {
    match tool {
        Tool::Claude => s.live_claude,
        _ => s.live_codex,
    }
}

pub fn tone(used: f32) -> Tone {
    match used {
        u if u >= 95.0 => Tone::Full,
        u if u >= 80.0 => Tone::Near,
        _ => Tone::Calm,
    }
}

pub fn draw(ui: &Ui, page: &Page) -> Result<()> {
    let text = ui.lang.t("Your real plan limits. Each tool signs you in itself, so rustymeter never sees a password.");
    ui.paragraph(text, Area(PAD, TOP, INNER, 48.0), 11.5, ui.p().second)?;
    for (i, tool) in TOOLS.into_iter().enumerate() {
        card(ui, CARDS_TOP + i as f32 * (CARD + 8.0), tool, &page.accounts[i], live(page.settings, tool))?;
    }
    Ok(())
}

fn card(ui: &Ui, top: f32, tool: Tool, a: &Account, live: bool) -> Result<()> {
    let (p, l) = (ui.p(), ui.lang);
    let (left, right) = (PAD + 12.0, RIGHT - 12.0);
    ui.fill(Area(PAD, top, INNER, CARD), 10.0, p.card)?;
    ui.outline(Area(PAD, top, INNER, CARD), 10.0, p.border)?;
    let account = match tool {
        Tool::Claude => "Claude",
        _ => "Codex (ChatGPT)",
    };
    ui.text(account, Area(left, top + 9.0, 160.0, 20.0), 13.5, true, Align::Left, p.text)?;
    let now = now();
    let limits = a.limits.as_ref().map(|l| l.live(now)).unwrap_or_default();
    if let Some(plan) = a.limits.as_ref().and_then(|l| l.plan.as_deref()) {
        let x = left + ui.width(account, 13.5, true) + 7.0;
        ui.text(plan, Area(x, top + 10.0, 90.0, 19.0), 12.0, false, Align::Left, p.second)?;
    }
    let say = |text: &str| ui.paragraph(text, Area(left, top + 34.0, right - left, CARD - 70.0), 12.0, p.second).map(drop);
    let button = |text: &str, main: bool, hit: Hit| ui.button(right, top + CARD - 36.0, text, main, hit).map(drop);
    let name = tool.name();

    // Limits that are known are shown, also when they come from the tool's own note and nobody is asked.
    if !limits.is_empty() {
        let as_of = l.with("as of {}", &ui.when(a.limits.as_ref().map_or(now, |l| l.at)));
        if matches!(a.state, State::SignedIn | State::Unknown) {
            ui.toggle(right, top + 10.0, live, Hit::Live(tool))?;
            let live = l.t("Live");
            ui.text(live, Area(right - 142.0, top + 9.0, 98.0, 20.0), 11.5, false, Align::Right, p.second)?;
        }
        for (i, limit) in limits.iter().take(2).enumerate() {
            window(ui, Area(left, top + 36.0 + i as f32 * 37.0, right - left, 34.0), limit)?;
        }
        let y = top + CARD - 23.0;
        ui.text(if a.asking { l.t("Looking...") } else { &as_of }, Area(left, y, right - left, 16.0), 11.0, false, Align::Left, p.third)?;
        return match a.state {
            State::SignedOut => ui.button(right, y - 9.0, l.t("Sign in"), true, Hit::SignIn(tool)).map(drop),
            State::Missing if a.installer => ui.button(right, y - 9.0, l.t("Install and sign in"), true, Hit::Install(tool)).map(drop),
            _ => Ok(()),
        };
    }
    match a.state {
        State::Unknown => say(l.t("Looking...")),
        State::Missing if a.installer => {
            say(&if a.not_installed {
                l.with("{} was not installed. Try again, or get it from its website.", name)
            } else {
                l.with("{} does the sign-in and is not on this PC yet. One click installs it, and then your browser opens.", name)
            })?;
            let left = ui.button(right, top + CARD - 36.0, l.t("Install and sign in"), true, Hit::Install(tool))?;
            // (a language with long words has no room for the second one)
            if left - 8.0 - ui.width(l.t("Website"), 12.0, false) - 30.0 > PAD + 8.0 {
                ui.button(left - 8.0, top + CARD - 36.0, l.t("Website"), false, Hit::Site(tool))?;
            }
            Ok(())
        }
        State::Missing => {
            say(&l.with("{} is not on this PC. It signs you in and knows your limits.", name))?;
            button(&l.with("Get {}", name), true, Hit::Site(tool))
        }
        State::Installing => say(&l.with("{} is being installed in the window that opened. The sign-in comes next.", name)),
        State::SignedOut => {
            say(&l.with("Not signed in. {} opens a window, and then your browser.", name))?;
            button(l.t("Sign in"), true, Hit::SignIn(tool))
        }
        State::SigningIn => say(l.t("Finish the sign-in in the window that opened.")),
        State::Key => say(l.t("Signed in with an API key, which has no plan limits. Its cost is on the Usage tab.")),
        State::SignedIn if a.asking => say(l.t("Looking...")),
        State::SignedIn if live && a.failed => {
            say(&l.with("{} gave no limits. An update of it can help.", name))?;
            button(l.t("Try again"), false, Hit::Again(tool))
        }
        State::SignedIn if live => say(l.t("Looking...")),
        State::SignedIn => {
            say(&l.with("Signed in. {} can ask for your limits every 5 minutes. It goes online for that and uses no tokens.", name))?;
            button(l.t("Show my limits"), true, Hit::Live(tool))
        }
    }
}

fn window(ui: &Ui, a: Area, limit: &Limit) -> Result<()> {
    let (p, l) = (ui.p(), ui.lang);
    let color = tone_color(p, tone(limit.used));
    let percent = format!("{:.0}%", limit.used);
    ui.text(&window_name(ui.lang, limit.minutes), Area(a.0, a.1, a.2 * 0.4, 17.0), 12.0, false, Align::Left, p.text)?;
    ui.text(&percent, Area(a.0 + a.2 - 44.0, a.1, 44.0, 17.0), 12.5, true, Align::Right, color.unwrap_or(p.text))?;
    if let Some(t) = limit.resets_at {
        ui.text(&l.with("starts again {}", &ui.when(t)), Area(a.0 + a.2 * 0.24, a.1, a.2 * 0.76 - 48.0, 17.0), 11.0, false, Align::Right, p.third)?;
    }
    ui.bar(Area(a.0, a.1 + 21.0, a.2, 5.0), limit.used / 100.0, color.unwrap_or(p.accent))
}

/// `5 hours`, `Week`, `30 days`.
pub fn window_name(l: rustymeter::lang::Lang, minutes: u32) -> String {
    match minutes {
        10_080 => l.t("Week").into(),
        m if m >= 1440 => l.with("{} days", &(m / 1440).to_string()),
        m => l.with("{} hours", &m.div_ceil(60).to_string()),
    }
}

const _: () = assert!(CARD >= 128.0);
