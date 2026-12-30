//! The cost of today, 7 or 30 days, listed by project, model, tool or day.

use rustymeter::Tool;
use rustymeter::lang::Lang;
use rustymeter::report::{Report, Row, dollars, short, usual_day};
use windows::core::Result;

use super::super::Numbers;
use super::super::accounts::TOOLS;
use super::super::canvas::{Align, Area};
use super::ui::Ui;
use super::{HEIGHT, Hit, INNER, PAD, Page, RIGHT, State, TOP, note};

const PERIODS_TOP: f32 = TOP + 46.0;
const VIEWS_TOP: f32 = PERIODS_TOP + 34.0;
const SWITCH: f32 = 28.0;
const ROWS_TOP: f32 = VIEWS_TOP + 36.0;
const ROW: f32 = 31.0;
/// Rows that fit. The wheel and the arrow keys bring the others.
pub const ROWS: usize = 6;
/// The view that lists days.
const DAYS: usize = 3;

pub fn rows<'a>(s: &State, n: &'a Numbers) -> &'a [Row] {
    let r: &Report = &n.reports[s.period];
    [&r.projects, &r.models, &r.tools, &r.days][s.view]
}

pub fn draw(ui: &Ui, page: &Page) -> Result<()> {
    let (p, l, s) = (ui.p(), ui.lang, ui.state);
    let n = page.numbers;
    let total = n.map(|n| n.reports[s.period].total);
    let cost = total.map_or("...".into(), |t| if t.cost_text() == "no price" { l.t("no price").into() } else { t.cost_text() });
    ui.text(&cost, Area(PAD, TOP, INNER * 0.6, 38.0), 27.0, true, Align::Left, p.text)?;
    if let (Some(n), Some(t)) = (n, total) {
        ui.text(&l.with("{} tokens", &short(t.tokens)), Area(PAD + INNER * 0.5, TOP + 2.0, INNER * 0.5, 17.0), 12.0, false, Align::Right, p.second)?;
        if let Some(usual) = usual_day(&n.reports[2]) {
            ui.text(&l.with("usual day {}", &dollars(usual)), Area(PAD + INNER * 0.5, TOP + 19.0, INNER * 0.5, 17.0), 11.5, false, Align::Right, p.third)?;
        }
    }
    ui.switch(Area(PAD, PERIODS_TOP, INNER, SWITCH), &[l.t("Today"), l.t("7 days"), l.t("30 days")], s.period, Hit::Period)?;
    ui.switch(Area(PAD, VIEWS_TOP, INNER, SWITCH), &[l.t("Projects"), l.t("Models"), l.t("Tools"), l.t("Days")], s.view, Hit::View)?;

    let rows = n.map_or(&[][..], |n| rows(s, n));
    match n {
        None => note(ui, l.t("Reading the logs..."), ROWS_TOP + 30.0)?,
        Some(n) if total.is_some_and(|t| t.tokens == 0) => nothing(ui, n)?,
        Some(_) => list(ui, rows)?,
    }

    let more = rows.len().saturating_sub(s.first_row + ROWS);
    let first = if more > 0 && total.is_some_and(|t| t.tokens > 0) { l.with("{} more below", &more.to_string()) } else { l.t("An estimate at API prices, not your bill.").into() };
    let second = n.map(|n| fine_print(l, n, total.is_some_and(|t| t.unpriced > 0))).unwrap_or_default();
    if page.no_room {
        let line = Area(PAD - 4.0, HEIGHT - 44.0, INNER + 8.0, 20.0);
        ui.press(line, 6.0, Hit::MakeRoom(true))?;
        ui.text(l.t("No room in the Dock. Make some?"), Area(PAD, HEIGHT - 43.0, INNER, 18.0), 12.0, true, Align::Left, p.near)?;
    } else {
        ui.text(&first, Area(PAD, HEIGHT - 42.0, INNER, 15.0), 11.0, false, Align::Left, p.second)?;
    }
    ui.text(&second, Area(PAD, HEIGHT - 25.0, INNER, 15.0), 11.0, false, Align::Left, p.third)
}

fn list(ui: &Ui, rows: &[Row]) -> Result<()> {
    let (p, l, s) = (ui.p(), ui.lang, ui.state);
    // The bars compare costs, or tokens where no row has a cost.
    let most_cost = rows.iter().map(|r| r.sum.cost).fold(0.0, f64::max);
    let most_tokens = rows.iter().map(|r| r.sum.tokens).max().unwrap_or(0).max(1) as f64;
    for (i, row) in rows.iter().skip(s.first_row).take(ROWS).enumerate() {
        let top = ROWS_TOP + i as f32 * ROW;
        ui.press(Area(PAD - 6.0, top, INNER + 12.0, ROW), 6.0, Hit::Row(i))?;
        let name = if s.view == DAYS { day(l, &row.name) } else { row.name.clone() };
        let line = |x: f32, w: f32| Area(PAD + INNER * x, top + 3.0, INNER * w, 19.0);
        ui.text(&name, line(0.0, 0.52), 12.5, false, Align::Left, p.text)?;
        ui.text(&short(row.sum.tokens), line(0.53, 0.2), 11.5, false, Align::Right, p.third)?;
        ui.text(&row.sum.cost_text(), line(0.74, 0.26), 12.5, true, Align::Right, p.text)?;
        let part = if most_cost > 0.0 { row.sum.cost / most_cost } else { row.sum.tokens as f64 / most_tokens } as f32;
        ui.bar(Area(PAD, top + 24.0, INNER, 3.0), part, p.accent)?;
    }
    Ok(())
}

/// Nothing to list: was there no use, or are there no logs? The two look the same and are not.
fn nothing(ui: &Ui, n: &Numbers) -> Result<()> {
    let (p, l) = (ui.p(), ui.lang);
    let mut y = ROWS_TOP + 2.0;
    match n.newest {
        Some(newest) => {
            ui.text(l.t("No AI coding in this time"), Area(PAD, y, INNER, 20.0), 13.0, true, Align::Left, p.text)?;
            let last = chrono::DateTime::<chrono::Local>::from(newest).timestamp();
            ui.text(&l.with("Last used: {}", &ui.when(last)), Area(PAD, y + 20.0, INNER, 18.0), 12.0, false, Align::Left, p.second)?;
            y += 46.0;
        }
        None => {
            ui.text(l.t("No logs found on this PC"), Area(PAD, y, INNER, 20.0), 13.0, true, Align::Left, p.text)?;
            ui.text(l.t("Looked in:"), Area(PAD, y + 20.0, INNER, 17.0), 11.5, false, Align::Left, p.second)?;
            y += 37.0;
            for (folder, _) in n.folders.iter().take(3) {
                ui.text(&home_short(&folder.to_string_lossy()), Area(PAD + 8.0, y, INNER - 8.0, 16.0), 11.5, false, Align::Left, p.second)?;
                y += 16.0;
            }
            let others = Tool::ALL.into_iter().filter(|t| !TOOLS.contains(t)).map(Tool::name).collect::<Vec<_>>().join(", ");
            y += ui.paragraph(&l.with("And for {}", &others), Area(PAD, y, INNER, 34.0), 11.5, p.second)? + 8.0;
        }
    }
    let text = l.t("Chats in the Claude and ChatGPT apps or on the web leave no log here, so they have no cost here. Claude chats do count in the plan limits on the Accounts tab.");
    ui.paragraph(text, Area(PAD, y, INNER, HEIGHT - 48.0 - y), 11.5, p.third).map(drop)
}

/// The home folder as `~`, so that the folder's own name is what is seen.
fn home_short(path: &str) -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => path.into(),
    }
}

/// What has to be known about the numbers above.
pub fn fine_print(l: Lang, n: &Numbers, unpriced: bool) -> String {
    if n.own_prices_failed {
        l.t("Your prices.json has a mistake, so it is not used.").into()
    } else if unpriced {
        l.t("+ means some tokens are of a model without a known price.").into()
    } else {
        l.with("Prices of {}. Read from logs on this PC only.", &n.as_of)
    }
}

/// `2026-12-30` as `Wed 30 Dec`.
pub fn day(l: Lang, iso: &str) -> String {
    iso.parse::<chrono::NaiveDate>().map_or_else(|_| iso.into(), |d| l.day(d))
}

/// Today's numbers as text, for a stand-up note or a chat.
pub fn as_text(n: &Numbers) -> String {
    let today = &n.reports[0];
    let mut text = format!("AI coding today: {} (estimate at API prices), {} tokens\r\n", today.total.cost_text(), short(today.total.tokens));
    for (title, rows) in [("Projects", &today.projects), ("Models", &today.models), ("Tools", &today.tools)] {
        if !rows.is_empty() {
            text += &format!("\r\n{title}\r\n");
        }
        for r in rows {
            text += &format!("- {}: {}, {} tokens\r\n", r.name, r.sum.cost_text(), short(r.sum.tokens));
        }
    }
    text
}

// (the rows end above the notes, and a switch is not cut off by the panel's edge)
const _: () = assert!(ROWS_TOP + ROW * ROWS as f32 <= HEIGHT - 44.0 && RIGHT < super::WIDTH);
