//! The panel: the cost of today, 7 or 30 days, listed by project, model or day.

use rustymeter::report::{Report, Row, short};
use windows::core::Result;

use super::Numbers;
use super::canvas::{Align, Area, Canvas, Style};
use super::look::Look;

/// Lengths at 96 dpi and 100 % text. Everything grows with both.
pub const WIDTH: f32 = 372.0;
pub const HEIGHT: f32 = 478.0;
const PAD: f32 = 18.0;
const INNER: f32 = WIDTH - 2.0 * PAD;
const PERIODS_TOP: f32 = 88.0;
const VIEWS_TOP: f32 = 128.0;
const SWITCH: f32 = 30.0;
const ROWS_TOP: f32 = 168.0;
const ROW: f32 = 33.0;
/// Rows that fit. The wheel and the arrow keys bring the others.
pub const ROWS: usize = 8;

const PERIODS: [&str; 3] = ["Today", "7 days", "30 days"];
const VIEWS: [&str; 3] = ["Projects", "Models", "Days"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Period(usize),
    View(usize),
    Row(usize),
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub period: usize,
    pub view: usize,
    pub first_row: usize,
    pub hover: Option<Hit>,
}

/// What lies at a point, given in the panel's own lengths.
pub fn hit(x: f32, y: f32) -> Option<Hit> {
    if !(PAD..PAD + INNER).contains(&x) {
        return None;
    }
    let third = (((x - PAD) / (INNER / 3.0)) as usize).min(2);
    if (PERIODS_TOP..PERIODS_TOP + SWITCH).contains(&y) {
        Some(Hit::Period(third))
    } else if (VIEWS_TOP..VIEWS_TOP + SWITCH).contains(&y) {
        Some(Hit::View(third))
    } else if (ROWS_TOP..ROWS_TOP + ROW * ROWS as f32).contains(&y) {
        Some(Hit::Row(((y - ROWS_TOP) / ROW) as usize))
    } else {
        None
    }
}

impl State {
    pub fn press(&mut self, hit: Hit) {
        match hit {
            Hit::Period(i) => self.period = i,
            Hit::View(i) => self.view = i,
            Hit::Row(_) => return,
        }
        self.first_row = 0;
    }

    pub fn scroll(&mut self, rows: isize, n: &Numbers) {
        let last = self.rows(n).len().saturating_sub(ROWS);
        self.first_row = self.first_row.saturating_add_signed(rows).min(last);
    }

    fn report<'a>(&self, n: &'a Numbers) -> &'a Report {
        &n.reports[self.period]
    }

    fn rows<'a>(&self, n: &'a Numbers) -> &'a [Row] {
        let r = self.report(n);
        [&r.projects, &r.models, &r.days][self.view]
    }
}

pub fn draw(c: &Canvas, look: &Look, s: &State, n: Option<&Numbers>, unit: f32) -> Result<()> {
    let p = &look.panel;
    let area = |x: f32, y: f32, w: f32, h: f32| Area(x * unit, y * unit, w * unit, h * unit);
    let style = |size: f32, bold: bool, align: Align, color| Style { font: &look.font, size: size * unit, bold, align, color };
    c.fill(area(0.0, 0.0, WIDTH, HEIGHT), 14.0 * unit, p.back)?;
    c.outline(area(0.0, 0.0, WIDTH, HEIGHT), 14.0 * unit, p.border)?;

    let total = n.map(|n| s.report(n).total);
    c.text("AI coding cost", area(PAD, 14.0, INNER, 18.0), &style(12.0, false, Align::Left, p.second))?;
    let cost = total.map_or("...".into(), |t| t.cost_text());
    c.text(&cost, area(PAD, 32.0, INNER * 0.62, 44.0), &style(30.0, true, Align::Left, p.text))?;
    if let Some(t) = total {
        c.text(&format!("{} tokens", short(t.tokens)), area(PAD + INNER * 0.62, 44.0, INNER * 0.38, 24.0), &style(12.5, false, Align::Right, p.second))?;
    }

    for (top, names, chosen, hit) in [(PERIODS_TOP, PERIODS, s.period, Hit::Period as fn(usize) -> Hit), (VIEWS_TOP, VIEWS, s.view, Hit::View)] {
        c.fill(area(PAD, top, INNER, SWITCH), 8.0 * unit, p.card)?;
        c.outline(area(PAD, top, INNER, SWITCH), 8.0 * unit, p.border)?;
        for (i, name) in names.into_iter().enumerate() {
            let part = area(PAD + 3.0 + i as f32 * (INNER - 6.0) / 3.0, top + 3.0, (INNER - 6.0) / 3.0, SWITCH - 6.0);
            let color = if i == chosen {
                c.fill(part, 6.0 * unit, p.accent)?;
                p.accent_text
            } else {
                if s.hover == Some(hit(i)) {
                    c.fill(part, 6.0 * unit, p.hover)?;
                }
                p.text
            };
            c.text(name, part, &style(12.5, i == chosen, Align::Center, color))?;
        }
    }

    let rows = n.map_or(&[][..], |n| s.rows(n));
    let empty = match n {
        None => Some("Reading the logs..."),
        Some(n) if n.files == 0 => Some("No Claude Code or Codex logs from the last 30 days"),
        Some(_) if rows.is_empty() => Some("Nothing yet"),
        Some(_) => None,
    };
    if let Some(text) = empty {
        c.text(text, area(PAD, ROWS_TOP, INNER, ROW * 3.0), &style(12.5, false, Align::Center, p.second))?;
    }
    // The bars compare costs, or tokens where no row has a cost.
    let most_cost = rows.iter().map(|r| r.sum.cost).fold(0.0, f64::max);
    let most_tokens = rows.iter().map(|r| r.sum.tokens).max().unwrap_or(0).max(1) as f64;
    for (i, row) in rows.iter().skip(s.first_row).take(ROWS).enumerate() {
        let top = ROWS_TOP + i as f32 * ROW;
        if s.hover == Some(Hit::Row(i)) {
            c.fill(area(PAD - 6.0, top, INNER + 12.0, ROW), 6.0 * unit, p.hover)?;
        }
        let name = if s.view == 2 { day(&row.name) } else { row.name.clone() };
        let line = |x: f32, w: f32| area(PAD + INNER * x, top + 3.0, INNER * w, 20.0);
        c.text(&name, line(0.0, 0.52), &style(12.5, false, Align::Left, p.text))?;
        c.text(&short(row.sum.tokens), line(0.53, 0.2), &style(11.5, false, Align::Right, p.third))?;
        c.text(&row.sum.cost_text(), line(0.74, 0.26), &style(12.5, true, Align::Right, p.text))?;
        let part = if most_cost > 0.0 { row.sum.cost / most_cost } else { row.sum.tokens as f64 / most_tokens } as f32;
        c.fill(area(PAD, top + 25.0, INNER, 3.0), 1.5 * unit, p.hover)?;
        if part > 0.0 {
            c.fill(area(PAD, top + 25.0, (INNER * part).max(3.0), 3.0), 1.5 * unit, p.accent)?;
        }
    }

    let more = rows.len().saturating_sub(s.first_row + ROWS);
    let (first, second) = n.map_or(Default::default(), |n| notes(n, total.is_some_and(|t| t.unpriced > 0), more));
    c.text(&first, area(PAD, HEIGHT - 42.0, INNER, 15.0), &style(11.0, false, Align::Left, p.second))?;
    c.text(&second, area(PAD, HEIGHT - 26.0, INNER, 15.0), &style(11.0, false, Align::Left, p.third))
}

/// The two lines at the bottom: what has to be known about the numbers above.
fn notes(n: &Numbers, unpriced: bool, more: usize) -> (String, String) {
    let first = match more {
        0 => "An estimate at API prices, not your bill.".into(),
        m => format!("{m} more below. An estimate at API prices, not your bill."),
    };
    let second = if n.own_prices_failed {
        "Your prices.json has a mistake, so it is not used.".into()
    } else if unpriced {
        "+ means some tokens are of a model without a known price.".into()
    } else {
        format!("Prices of {}. Read from logs on this PC only.", n.as_of)
    };
    (first, second)
}

/// `2026-12-30` as `Wed 30 Dec`.
fn day(iso: &str) -> String {
    iso.parse::<chrono::NaiveDate>().map_or_else(|_| iso.into(), |d| d.format("%a %-d %b").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustymeter::report::Sum;

    fn numbers(projects: usize) -> Numbers {
        let row = |i: usize| Row { name: format!("p{i}"), sum: Sum::default() };
        let report = Report { projects: (0..projects).map(row).collect(), ..Default::default() };
        Numbers { reports: [report.clone(), report.clone(), report], files: 1, as_of: "2026-12-30".into(), own_prices_failed: false }
    }

    #[test]
    fn a_point_finds_the_switch_or_row_under_it() {
        assert_eq!(hit(PAD + 1.0, PERIODS_TOP + 1.0), Some(Hit::Period(0)));
        assert_eq!(hit(WIDTH / 2.0, PERIODS_TOP + 1.0), Some(Hit::Period(1)));
        assert_eq!(hit(WIDTH - PAD - 0.01, VIEWS_TOP + SWITCH - 1.0), Some(Hit::View(2)));
        assert_eq!(hit(WIDTH / 2.0, ROWS_TOP + ROW * 7.5), Some(Hit::Row(7)));
        for (x, y) in [(2.0, PERIODS_TOP + 1.0), (WIDTH - 2.0, ROWS_TOP + 1.0), (WIDTH / 2.0, 20.0), (WIDTH / 2.0, HEIGHT - 5.0)] {
            assert_eq!(hit(x, y), None);
        }
        assert!(ROWS_TOP + ROW * ROWS as f32 <= HEIGHT - 42.0, "the rows end above the notes");
    }

    #[test]
    fn scrolling_stops_at_both_ends_and_a_switch_starts_at_the_top() {
        let (mut s, n) = (State::default(), numbers(10));
        s.scroll(-1, &n);
        assert_eq!(s.first_row, 0);
        s.scroll(9, &n);
        assert_eq!(s.first_row, 2);
        s.press(Hit::Row(3));
        assert_eq!(s.first_row, 2);
        s.press(Hit::Period(2));
        assert_eq!((s.period, s.first_row), (2, 0));
        s.scroll(1, &numbers(3));
        assert_eq!(s.first_row, 0);
    }

    #[test]
    fn the_notes_say_what_the_numbers_leave_out() {
        let mut n = numbers(1);
        assert!(notes(&n, false, 0).1.contains("2026-12-30"));
        assert!(notes(&n, true, 3).0.starts_with("3 more") && notes(&n, true, 3).1.starts_with('+'));
        n.own_prices_failed = true;
        assert!(notes(&n, true, 0).1.contains("prices.json"));
        assert_eq!((day("2026-12-30"), day("x")), ("Wed 30 Dec".into(), "x".into()));
    }
}
