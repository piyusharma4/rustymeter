//! How much of a plan is used, as the tools themselves say it. This module only reads; asking is the add-on's part
//! (`app/accounts.rs`).
//!
//! Three sources, none of them a password or a token:
//!
//! - Claude Code notes the last answer it got in `.claude.json`, under `cachedUsageUtilization`.
//! - Codex writes its limits into the session's log beside the token counts.
//! - Codex's app server answers `account/rateLimits/read`.

use serde::Deserialize;
use serde_json::Value;

/// One window of a plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    /// How long the window is: 300 for five hours, 10080 for a week.
    pub minutes: u32,
    /// Percent, 0 to 100.
    pub used: f32,
    /// When it starts again, in seconds since 1970. `None` while nothing of it is used.
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    /// When the tool said so, in seconds since 1970.
    pub at: i64,
    pub list: Vec<Limit>,
    pub plan: Option<String>,
}

impl Limits {
    /// The windows that still count at `now`, the shortest first. One that started again since says nothing any more.
    pub fn live(&self, now: i64) -> Vec<Limit> {
        let mut list: Vec<Limit> = self.list.iter().copied().filter(|l| l.used.is_finite() && l.resets_at.is_none_or(|t| t > now)).collect();
        list.sort_by_key(|l| l.minutes);
        list
    }

    /// The window that will stop the work first.
    pub fn fullest(&self, now: i64) -> Option<Limit> {
        self.live(now).into_iter().max_by(|a, b| a.used.total_cmp(&b.used))
    }

    /// The later of two answers. A plan's name is kept when the newer one does not carry it.
    pub fn newer(self, other: Limits) -> Limits {
        let (new, old) = if other.at > self.at { (other, self) } else { (self, other) };
        Limits { plan: new.plan.clone().or(old.plan), ..new }
    }
}

/// The part of `.claude.json` that is read. The rest of the file (the account, the projects) is skipped while parsing.
#[derive(Deserialize)]
struct Notes {
    #[serde(default, rename = "cachedUsageUtilization")]
    usage: Option<Value>,
}

pub fn from_claude_notes(json: &[u8]) -> Option<Limits> {
    let said = serde_json::from_slice::<Notes>(json).ok()?.usage?;
    let window = |name: &str, minutes: u32| {
        let w = &said["utilization"][name];
        let resets_at = w["resets_at"].as_str().and_then(crate::millis).map(|t| t / 1000);
        Some(Limit { minutes, used: w["utilization"].as_f64()? as f32, resets_at })
    };
    let list: Vec<Limit> = [window("five_hour", 300), window("seven_day", 10_080)].into_iter().flatten().collect();
    (!list.is_empty()).then_some(Limits { at: said["fetchedAtMs"].as_i64()? / 1000, list, plan: None })
}

/// `rate_limits` in a line of a Codex log. Limits for one model only (they carry another `limit_id`) are left out.
#[derive(Deserialize)]
pub(crate) struct Logged {
    #[serde(default)]
    limit_id: Option<String>,
    #[serde(default)]
    primary: Option<Window>,
    #[serde(default)]
    secondary: Option<Window>,
    #[serde(default)]
    plan_type: Option<String>,
}

#[derive(Deserialize)]
struct Window {
    used_percent: f32,
    #[serde(default)]
    window_minutes: Option<u32>,
    #[serde(default)]
    resets_at: Option<i64>,
}

impl Logged {
    pub(crate) fn limits(self, at: i64) -> Option<Limits> {
        if self.limit_id.is_some_and(|id| id != "codex") {
            return None;
        }
        let window = |w: Window| Some(Limit { minutes: w.window_minutes?, used: w.used_percent, resets_at: w.resets_at });
        let list: Vec<Limit> = [self.primary, self.secondary].into_iter().flatten().filter_map(window).collect();
        (!list.is_empty()).then_some(Limits { at, list, plan: self.plan_type.as_deref().and_then(plan) })
    }
}

/// The `result` of the app server's `account/rateLimits/read`.
pub fn from_codex_server(result: &Value, at: i64) -> Option<Limits> {
    let codex = &result["rateLimitsByLimitId"]["codex"];
    let all = if codex.is_object() { codex } else { &result["rateLimits"] };
    let window = |name: &str| {
        let w = &all[name];
        Some(Limit { minutes: w["windowDurationMins"].as_u64()?.try_into().ok()?, used: w["usedPercent"].as_f64()? as f32, resets_at: w["resetsAt"].as_i64() })
    };
    let list: Vec<Limit> = [window("primary"), window("secondary")].into_iter().flatten().collect();
    (!list.is_empty()).then_some(Limits { at, list, plan: all["planType"].as_str().and_then(plan) })
}

/// A plan's name as a person writes it: `plus` is Plus. Names that are only codes are left out.
pub fn plan(name: &str) -> Option<String> {
    let known = ["free", "go", "plus", "pro", "max", "ultra", "team", "business", "enterprise", "edu"];
    known.contains(&name).then(|| name[..1].to_uppercase() + &name[1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_codes_note_is_read_and_nothing_else_of_the_file() {
        let json = br#"{"oauthAccount":{"emailAddress":"x"},"cachedUsageUtilization":{"fetchedAtMs":1798237425746,"utilization":{
            "five_hour":{"utilization":34.5,"resets_at":"2026-12-25T23:00:00.5+00:00"},"seven_day":{"utilization":0,"resets_at":null},"seven_day_opus":null}}}"#;
        let l = from_claude_notes(json).unwrap();
        assert_eq!((l.at, l.list.len()), (1_798_237_425, 2));
        assert_eq!(l.list[0], Limit { minutes: 300, used: 34.5, resets_at: Some(1_798_239_600) });
        assert_eq!(l.list[1].resets_at, None);
        for nothing in [&b"{}"[..], br#"{"cachedUsageUtilization":null}"#, br#"{"cachedUsageUtilization":{"fetchedAtMs":1,"utilization":{}}}"#, b"no json"] {
            assert_eq!(from_claude_notes(nothing), None);
        }
    }

    #[test]
    fn codex_says_it_in_two_spellings() {
        let log = r#"{"limit_id":"codex","primary":{"used_percent":12.0,"window_minutes":300,"resets_at":1798900000},"secondary":{"used_percent":70.5,"window_minutes":10080,"resets_at":1799000000},"plan_type":"plus"}"#;
        let logged = serde_json::from_str::<Logged>(log).unwrap().limits(5).unwrap();
        let server = serde_json::json!({"rateLimits":{},"rateLimitsByLimitId":{"codex":{"planType":"plus",
            "primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1798900000},"secondary":{"usedPercent":70.5,"windowDurationMins":10080,"resetsAt":1799000000}}}});
        assert_eq!(Some(logged.clone()), from_codex_server(&server, 5));
        assert_eq!((logged.plan.as_deref(), logged.list.len()), (Some("Plus"), 2));
        let of_a_model = log.replace("\"codex\"", "\"codex_other\"");
        assert_eq!(serde_json::from_str::<Logged>(&of_a_model).unwrap().limits(5), None);
        let old = serde_json::json!({"rateLimits":{"primary":{"usedPercent":3,"windowDurationMins":300}}});
        assert_eq!(from_codex_server(&old, 1).unwrap().list[0].used, 3.0);
        assert_eq!(from_codex_server(&serde_json::json!({"rateLimits":{"primary":null}}), 1), None);
    }

    #[test]
    fn a_window_that_started_again_does_not_count_and_the_fullest_one_leads() {
        let l = |minutes, used, resets_at| Limit { minutes, used, resets_at };
        let all = Limits { at: 1, list: vec![l(10_080, 60.0, Some(900)), l(300, 90.0, Some(100)), l(60, 5.0, None)], plan: None };
        assert_eq!(all.live(500).iter().map(|l| l.minutes).collect::<Vec<_>>(), [60, 10_080]);
        assert_eq!(all.fullest(500).map(|l| l.minutes), Some(10_080));
        assert_eq!(all.fullest(50).map(|l| l.minutes), Some(300));
        assert_eq!(all.fullest(5000).map(|l| l.minutes), Some(60));
    }

    #[test]
    fn the_later_answer_wins_and_keeps_the_plans_name() {
        let one = |at, plan: Option<&str>| Limits { at, list: vec![], plan: plan.map(str::to_string) };
        assert_eq!(one(1, Some("Plus")).newer(one(2, None)), one(2, Some("Plus")));
        assert_eq!(one(2, None).newer(one(1, Some("Pro"))), one(2, Some("Pro")));
        assert_eq!((plan("plus").as_deref(), plan("hc_consumption"), plan("")), (Some("Plus"), None, None));
    }
}
