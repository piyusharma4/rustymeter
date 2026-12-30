//! Tokens to dollars. The prices are one file, `prices.json`, built into the program.

use std::collections::HashMap;

use serde::Deserialize;

use crate::{Event, Speed, Tokens};

const BUILT_IN: &str = include_str!("../prices.json");

/// Dollars per million tokens.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub write_5m: f64,
    pub write_1h: f64,
    pub read: f64,
    /// Fast mode multiplies everything. Without it a fast request has no known price.
    pub fast: Option<f64>,
    pub long: Option<Long>,
    pub before: Option<Before>,
}

/// A request with a longer prompt than `above` tokens costs more, all of it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Long {
    pub above: u64,
    /// Multiplies input, cache writes and cache reads.
    pub input: f64,
    pub output: f64,
}

/// Until this day (`2027-01-01`, by UTC) everything cost `times` as much.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Before {
    pub day: chrono::NaiveDate,
    pub times: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Prices {
    pub as_of: String,
    models: HashMap<String, Price>,
}

impl Prices {
    pub fn built_in() -> Prices {
        serde_json::from_str(BUILT_IN).expect("prices.json is checked by a test")
    }

    /// Your own prices over the built-in ones: a file with the same layout, holding only the models you want to add or change.
    pub fn with(mut self, own: &str) -> Result<Prices, serde_json::Error> {
        #[derive(Deserialize)]
        struct Own {
            models: HashMap<String, Price>,
        }
        let own: Own = serde_json::from_str(own)?;
        self.models.extend(own.models.into_iter().map(|(name, price)| (plain(&name), price)));
        Ok(self)
    }

    pub fn of(&self, model: &str) -> Option<&Price> {
        self.models.get(&plain(model))
    }

    /// The cost of a logged request, on the day it was sent. For a model without a price here it is what the tool itself says.
    pub fn of_event(&self, e: &Event) -> Option<f64> {
        let Some(cost) = self.cost(&e.model, e.speed, e.us_only, &e.tokens) else { return e.own_cost };
        let day = chrono::DateTime::from_timestamp_millis(e.at).unwrap_or_default().date_naive();
        Some(cost * self.of(&e.model).and_then(|p| p.before).filter(|b| day < b.day).map_or(1.0, |b| b.times))
    }

    /// What the request costs, or `None` when that is not known. Never a guess from a model with a similar name.
    pub fn cost(&self, model: &str, speed: Speed, us_only: bool, t: &Tokens) -> Option<f64> {
        let p = self.of(model)?;
        let all = match speed {
            Speed::Standard => 1.0,
            Speed::Fast => p.fast?,
            Speed::Other => return None,
        } * if us_only { 1.1 } else { 1.0 };
        let (input, output) = match p.long {
            Some(long) if t.prompt() > long.above => (long.input, long.output),
            _ => (1.0, 1.0),
        };
        let sent = t.input as f64 * p.input + t.write_5m as f64 * p.write_5m + t.write_1h as f64 * p.write_1h + t.read as f64 * p.read;
        Some((sent * input + t.output as f64 * p.output * output) * all / 1e6)
    }
}

/// A model's name without what clouds, dates and notes add to it:
/// `us.anthropic.claude-opus-4-5-20251101-v1:0` and `claude-opus-4-5[1m]` are both `claude-opus-4-5`.
pub fn plain(model: &str) -> String {
    let mut m = model.trim().to_ascii_lowercase();
    if let Some(at) = m.find('[') {
        m.truncate(at);
    }
    if let Some(at) = m.rfind('/') {
        m.drain(..=at);
    }
    if let Some(at) = m.find("anthropic.") {
        m.drain(..at + "anthropic.".len());
    }
    if let Some(at) = m.find('@') {
        m.truncate(at);
    }
    // Bedrock's revision: -v1 or -v1:0
    if let Some(at) = m.rfind("-v")
        && at + 2 < m.len()
        && m[at + 2..].bytes().all(|b| b.is_ascii_digit() || b == b':')
    {
        m.truncate(at);
    }
    // -20251101 or -2025-11-01
    let digits = |s: &str, lengths: &[usize]| {
        let parts: Vec<&str> = s.split('-').collect();
        parts.len() == lengths.len() && parts.iter().zip(lengths).all(|(p, n)| p.len() == *n && p.bytes().all(|b| b.is_ascii_digit()))
    };
    for (len, shape) in [(9, &[0, 8][..]), (11, &[0, 4, 2, 2][..])] {
        if m.len() > len && m.is_char_boundary(m.len() - len) && digits(&m[m.len() - len..], shape) {
            m.truncate(m.len() - len);
        }
    }
    // (Gemini CLI's own name for the same model)
    if let Some(short) = m.strip_suffix("-customtools") {
        m.truncate(short.len());
    }
    // "claude-opus-4.5" is how some hosts write it
    if m.starts_with("claude-") { m.replace('.', "-") } else { m }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILLION: u64 = 1_000_000;

    #[test]
    fn a_price_that_changed_is_taken_by_the_day_and_a_tools_own_cost_only_without_one() {
        let p = Prices::built_in();
        let at = |day: &str| chrono::DateTime::parse_from_rfc3339(&format!("{day}T12:00:00Z")).unwrap().timestamp_millis();
        let of = |model: &str, day: &str, own_cost| {
            let project = std::sync::Arc::new(crate::Project::new("p"));
            p.of_event(&Event { at: at(day), tool: crate::Tool::Gemini, project, model: model.into(), speed: Speed::Standard, us_only: false, tokens: Tokens { input: MILLION, ..Default::default() }, own_cost })
        };
        assert_eq!((of("gemini-3.8-flash", "2026-12-31", None), of("gemini-3.8-flash", "2027-01-01", Some(9.0))), (Some(0.75), Some(1.5)));
        assert_eq!((of("big-pickle", "2026-12-31", Some(0.5)), of("big-pickle", "2026-12-31", None)), (Some(0.5), None));
        assert_eq!(plain("gemini-3.1-pro-preview-customtools"), "gemini-3.1-pro-preview");
    }

    #[test]
    fn the_built_in_table_is_sound() {
        let p = Prices::built_in();
        assert!(p.models.len() > 30);
        for (name, price) in &p.models {
            assert_eq!(&plain(name), name, "a name that is looked up in another spelling is never found");
            assert!(price.read < price.input && price.input < price.output, "{name}");
            assert!(price.write_5m >= price.input && price.write_1h >= price.write_5m, "{name}");
        }
    }

    #[test]
    fn each_kind_of_token_has_its_own_price() {
        let p = Prices::built_in();
        let cost = |t: Tokens| p.cost("claude-opus-5-6", Speed::Standard, false, &t).unwrap();
        assert_eq!(cost(Tokens { input: MILLION, ..Default::default() }), 4.0);
        assert_eq!(cost(Tokens { output: MILLION, ..Default::default() }), 20.0);
        assert_eq!(cost(Tokens { write_5m: MILLION, ..Default::default() }), 5.0);
        assert_eq!(cost(Tokens { write_1h: MILLION, ..Default::default() }), 8.0);
        assert_eq!(cost(Tokens { read: MILLION, ..Default::default() }), 0.2);
    }

    #[test]
    fn fast_mode_and_us_only_multiply_the_price() {
        let p = Prices::built_in();
        let t = Tokens { output: MILLION, ..Default::default() };
        assert_eq!(p.cost("claude-opus-5-6", Speed::Fast, false, &t), Some(40.0));
        assert!((p.cost("claude-opus-5-6", Speed::Standard, true, &t).unwrap() - 22.0).abs() < 1e-9);
        assert_eq!(p.cost("claude-sonnet-5-6", Speed::Fast, false, &t), None, "no fast price is known for it");
        assert_eq!(p.cost("claude-opus-5-6", Speed::Other, false, &t), None);
    }

    #[test]
    fn a_long_prompt_raises_the_price_of_the_whole_request() {
        let p = Prices::built_in();
        let haiku = |read| p.cost("claude-haiku-5-5", Speed::Standard, false, &Tokens { output: MILLION, read, ..Default::default() }).unwrap();
        assert!((haiku(100_000) - 0.501).abs() < 1e-9, "at the limit is not above it");
        assert!((haiku(100_001) - 2.505).abs() < 1e-6);
        let gpt = p.cost("gpt-6.2-sol", Speed::Standard, false, &Tokens { input: 300_000, output: 100_000, ..Default::default() }).unwrap();
        assert!((gpt - (0.3 * 4.0 + 0.1 * 15.0)).abs() < 1e-9);
    }

    #[test]
    fn an_unknown_model_has_no_price_even_when_its_name_is_close() {
        let p = Prices::built_in();
        for name in ["claude-opus-9", "claude-opus-5-6-preview", "gpt-6.2", "", "<synthetic>"] {
            assert_eq!(p.cost(name, Speed::Standard, false, &Tokens::default()), None, "{name}");
        }
    }

    #[test]
    fn hosts_dates_and_notes_do_not_change_the_model() {
        for (logged, name) in [
            ("claude-opus-4-5-20251101", "claude-opus-4-5"),
            ("claude-opus-5-6[1m]", "claude-opus-5-6"),
            ("us.anthropic.claude-sonnet-4-5-20250929-v1:0", "claude-sonnet-4-5"),
            ("anthropic/claude-opus-4.5", "claude-opus-4-5"),
            ("claude-opus-4-1@20250805", "claude-opus-4-1"),
            ("claude-opus-4-20250514", "claude-opus-4"),
            ("gpt-5.5-2026-04-23", "gpt-5.5"),
            ("GPT-6.2-Sol", "gpt-6.2-sol"),
            ("é-20251101", "é"),
        ] {
            assert_eq!(plain(logged), name);
        }
    }

    #[test]
    fn your_own_prices_go_over_the_built_in_ones() {
        let own = r#"{"models":{"my-model":{"input":1,"output":2,"write_5m":1,"write_1h":1,"read":0.1},"claude-opus-5.6":{"input":1,"output":1,"write_5m":1,"write_1h":1,"read":1}}}"#;
        let p = Prices::built_in().with(own).unwrap();
        assert_eq!(p.of("my-model").unwrap().output, 2.0);
        assert_eq!(p.of("claude-opus-5-6").unwrap().output, 1.0);
        assert!(p.of("claude-sonnet-5-6").is_some());
        assert!(Prices::built_in().with("{").is_err());
        assert!(Prices::built_in().with(r#"{"models":{"m":{"inputt":1}}}"#).is_err(), "a typing mistake is not a price of zero");
    }
}
