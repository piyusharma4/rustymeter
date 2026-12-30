//! Adds the requests up: by day, by project, by model and by tool.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Days, Local, NaiveDate, Utc};

use crate::price::Prices;
use crate::{Event, Tokens, Tool};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    /// Dollars, of the requests whose price is known.
    pub cost: f64,
    pub tokens: u64,
    /// Tokens of requests without a known price. They are in `tokens` and not in `cost`.
    pub unpriced: u64,
}

impl Sum {
    fn add(&mut self, cost: Option<f64>, t: &Tokens) {
        self.tokens = self.tokens.saturating_add(t.total());
        match cost {
            Some(c) => self.cost += c,
            None => self.unpriced = self.unpriced.saturating_add(t.total()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub sum: Sum,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub total: Sum,
    /// The newest first, days without a request included.
    pub days: Vec<Row>,
    /// The most expensive first.
    pub projects: Vec<Row>,
    pub models: Vec<Row>,
    pub tools: Vec<Row>,
}

/// The clock a day is told by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clock {
    /// This computer's.
    Local,
    Utc,
}

impl Clock {
    pub fn day(self, at: i64) -> NaiveDate {
        let t = DateTime::<Utc>::from_timestamp_millis(at).unwrap_or_default();
        match self {
            Clock::Local => t.with_timezone(&Local).date_naive(),
            Clock::Utc => t.date_naive(),
        }
    }

    pub fn today(self) -> NaiveDate {
        self.day(Utc::now().timestamp_millis())
    }
}

/// The report over the `days` days that end with `today`.
pub fn report(events: &[Event], prices: &Prices, clock: Clock, today: NaiveDate, days: u32) -> Report {
    let days = days.max(1);
    let first = today.checked_sub_days(Days::new(u64::from(days - 1))).unwrap_or(today);
    let mut total = Sum::default();
    let mut by_day: BTreeMap<NaiveDate, Sum> = first.iter_days().take(days as usize).map(|d| (d, Sum::default())).collect();
    let (mut by_project, mut by_model, mut by_tool) = (HashMap::new(), HashMap::<String, Sum>::new(), HashMap::<Tool, Sum>::new());
    for e in events {
        let Some(day) = by_day.get_mut(&clock.day(e.at)) else { continue };
        let cost = prices.of_event(e);
        for sum in [&mut total, day, &mut by_project.entry(e.project.key()).or_insert_with(|| (&*e.project, Sum::default())).1, by_model.entry(crate::price::plain(&e.model)).or_default(), by_tool.entry(e.tool).or_default()] {
            Sum::add(sum, cost, &e.tokens);
        }
    }
    // Two folders of the same name are told apart by the folder above them.
    let mut names = HashSet::new();
    let twice: HashSet<String> = by_project.values().map(|(p, _)| p.name()).filter(|n| !names.insert(n.clone())).collect();
    let project = |p: &crate::Project| if twice.contains(&p.name()) { p.long_name() } else { p.name() };
    Report {
        total,
        days: by_day.into_iter().rev().map(|(d, sum)| Row { name: d.format("%Y-%m-%d").to_string(), sum }).collect(),
        projects: rows(by_project.into_values().map(|(p, sum)| (project(p), sum))),
        models: rows(by_model),
        tools: rows(by_tool.into_iter().map(|(t, sum)| (t.name().to_string(), sum))),
    }
}

/// What a usual day costs: the mean of the days before today that had a cost. `None` with fewer than three of them.
pub fn usual_day(month: &Report) -> Option<f64> {
    let before: Vec<f64> = month.days.iter().skip(1).map(|d| d.sum.cost).filter(|c| *c > 0.0).collect();
    (before.len() >= 3).then(|| before.iter().sum::<f64>() / before.len() as f64)
}

/// A folder the tools worked in, for going back to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    pub path: String,
    /// The tool used there last, and when (milliseconds since 1970).
    pub tool: Tool,
    pub at: i64,
}

/// The folders of these requests, the latest first.
pub fn recent(events: &[Event]) -> Vec<Recent> {
    let mut last: HashMap<&str, &Event> = HashMap::new();
    for e in events {
        let known = last.entry(e.project.key()).or_insert(e);
        if e.at > known.at {
            *known = e;
        }
    }
    let mut all: Vec<Recent> = last.into_values().map(|e| Recent { name: e.project.name(), path: e.project.path().into(), tool: e.tool, at: e.at }).collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then(a.path.cmp(&b.path)));
    all
}

fn rows(sums: impl IntoIterator<Item = (String, Sum)>) -> Vec<Row> {
    let mut rows: Vec<Row> = sums.into_iter().map(|(name, sum)| Row { name, sum }).collect();
    rows.sort_by(|a, b| b.sum.cost.total_cmp(&a.sum.cost).then(b.sum.tokens.cmp(&a.sum.tokens)).then(a.name.cmp(&b.name)));
    rows
}

/// `$0.00`, `$12.34`, `$1,234`.
pub fn dollars(cost: f64) -> String {
    if cost > 0.0 && cost < 0.005 {
        return "<$0.01".into();
    }
    if cost < 999.995 {
        return format!("${cost:.2}");
    }
    let whole = format!("{cost:.0}");
    let mut out = String::from("$");
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `950`, `12.3K`, `4.56M`.
pub fn short(tokens: u64) -> String {
    match tokens as f64 {
        n if n < 1e3 => tokens.to_string(),
        n if n < 999_950.0 => format!("{:.1}K", n / 1e3),
        n if n < 999_995_000.0 => format!("{:.2}M", n / 1e6),
        n => format!("{:.2}B", n / 1e9),
    }
}

impl Sum {
    /// The cost as it is shown: never a made-up one, and with a + when a part of the tokens has no known price.
    pub fn cost_text(&self) -> String {
        match (self.unpriced, self.tokens) {
            (0, _) => dollars(self.cost),
            (u, t) if u == t => "no price".into(),
            _ => format!("{}+", dollars(self.cost)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Project, Speed, Tool};
    use std::sync::Arc;

    fn event(at: &str, path: &str, model: &str, output: u64) -> Event {
        Event {
            at: crate::millis(at).unwrap(),
            tool: Tool::Claude,
            project: Arc::new(Project::new(path)),
            model: model.into(),
            speed: Speed::Standard,
            us_only: false,
            own_cost: None,
            tokens: Tokens { output, ..Default::default() },
        }
    }

    #[test]
    fn requests_are_added_up_by_day_project_and_model() {
        let events = [
            event("2026-12-30T00:00:00Z", r"C:\code\shop", "claude-opus-5-6", 1_000_000),
            event("2026-12-29T23:59:59Z", r"C:\code\shop", "claude-sonnet-5-6", 1_000_000),
            event("2026-12-29T12:00:00Z", r"D:\work\api", "mystery-1", 500),
            event("2026-12-20T12:00:00Z", r"D:\work\old", "claude-opus-5-6", 1_000_000),
        ];
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let r = report(&events, &Prices::built_in(), Clock::Utc, today, 3);
        let names = |rows: &[Row]| rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        assert_eq!(r.total, Sum { cost: 30.0, tokens: 2_000_500, unpriced: 500 });
        assert_eq!(names(&r.days), ["2026-12-30", "2026-12-29", "2026-12-28"]);
        assert_eq!((r.days[0].sum.cost, r.days[1].sum.cost, r.days[2].sum.tokens), (20.0, 10.0, 0));
        assert_eq!(names(&r.projects), ["shop", "api"]);
        assert_eq!(names(&r.models), ["claude-opus-5-6", "claude-sonnet-5-6", "mystery-1"]);
        assert_eq!((r.total.cost_text(), r.models[2].sum.cost_text()), ("$30.00+".into(), "no price".into()));
        assert_eq!(report(&events, &Prices::built_in(), Clock::Utc, today, 1).total.cost, 20.0);
    }

    #[test]
    fn projects_of_the_same_name_show_the_folder_above() {
        let events = [event("2026-12-30T01:00:00Z", "/a/one/app", "m", 1), event("2026-12-30T01:00:00Z", "/a/two/app/", "m", 2), event("2026-12-30T01:00:00Z", r"C:\Code\web", "m", 3), event("2026-12-30T01:00:00Z", "c:/code/web/", "m", 3)];
        let r = report(&events, &Prices::built_in(), Clock::Utc, NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(), 1);
        assert_eq!(r.projects.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["web", "two/app", "one/app"]);
    }

    #[test]
    fn numbers_are_short_enough_for_a_capsule() {
        for (cost, text) in [(0.0, "$0.00"), (0.001, "<$0.01"), (0.005, "$0.01"), (12.345, "$12.35"), (999.99, "$999.99"), (1234.5, "$1,234"), (1_234_567.0, "$1,234,567")] {
            assert_eq!(dollars(cost), text);
        }
        for (n, text) in [(0, "0"), (999, "999"), (1000, "1.0K"), (12_345, "12.3K"), (999_949, "999.9K"), (999_950, "1.00M"), (4_560_000, "4.56M"), (2_000_000_000, "2.00B")] {
            assert_eq!(short(n), text);
        }
    }

    #[test]
    fn the_folders_come_back_with_the_latest_first() {
        let at = |path: &str, tool: Tool, at: i64| Event { at, tool, project: std::sync::Arc::new(crate::Project::new(path)), model: "m".into(), speed: Default::default(), us_only: false, tokens: Tokens::default(), own_cost: None };
        let r = recent(&[at("C:\\a", Tool::Claude, 5), at("C:\\b", Tool::Claude, 7), at("c:/A/", Tool::Codex, 9)]);
        assert_eq!(r.iter().map(|r| (r.path.as_str(), r.tool)).collect::<Vec<_>>(), [("c:/A/", Tool::Codex), ("C:\\b", Tool::Claude)]);
    }

    #[test]
    fn a_usual_day_needs_a_few_days_and_leaves_today_out() {
        let day = |cost| Row { name: String::new(), sum: Sum { cost, tokens: 1, unpriced: 0 } };
        let month = |costs: &[f64]| Report { days: costs.iter().map(|c| day(*c)).collect(), ..Default::default() };
        assert_eq!(usual_day(&month(&[99.0, 1.0, 0.0, 2.0, 3.0])), Some(2.0));
        assert_eq!(usual_day(&month(&[99.0, 1.0, 2.0])), None);
    }
}
