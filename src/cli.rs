//! `rustymeter-cli`: the numbers of the capsule as text.

use std::process::ExitCode;

use rustymeter::price::Prices;
use rustymeter::report::{Clock, Report, Row, Sum, report, short};
use rustymeter::scan::{Roots, Scanner};

const HELP: &str = "\
What your AI coding cost, estimated from the logs on this computer at API prices.
On a subscription this is not your bill. This program opens no connection.

rustymeter-cli [today | week | month] [options]

  --days N        the last N days, today included
  --json          for another program
  --utc           days by UTC instead of this computer's clock
  --prices FILE   your own prices over the built-in ones
  --help          this text
  --version";

struct Args {
    days: u32,
    json: bool,
    clock: Clock,
    prices: Option<String>,
}

fn args(mut given: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args { days: 7, json: false, clock: Clock::Local, prices: None };
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "today" => a.days = 1,
            "week" => a.days = 7,
            "month" => a.days = 30,
            "--days" => a.days = given.next().and_then(|n| n.parse().ok()).filter(|n| (1..=3650).contains(n)).ok_or("--days needs a number from 1 to 3650")?,
            "--json" => a.json = true,
            "--utc" => a.clock = Clock::Utc,
            "--prices" => a.prices = Some(given.next().ok_or("--prices needs a file")?),
            "--help" | "-h" => return Err(HELP.into()),
            "--version" => return Err(format!("rustymeter {}", env!("CARGO_PKG_VERSION"))),
            other => return Err(format!("unknown option: {other}\n\n{HELP}")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    let a = match args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(text) if text.starts_with("What") || text.starts_with("rustymeter ") => {
            println!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(text) => {
            eprintln!("{text}");
            return ExitCode::from(2);
        }
    };
    let mut prices = Prices::built_in();
    if let Some(file) = &a.prices {
        prices = match std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|t| prices.with(&t).map_err(|e| e.to_string())) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{file}: {e}");
                return ExitCode::FAILURE;
            }
        };
    }
    let mut scanner = Scanner::new(Roots::usual(), a.days);
    scanner.refresh();
    let r = report(&scanner.events(), &prices, a.clock, a.clock.today(), a.days);
    if a.json {
        println!("{}", json(&r, &prices));
    } else {
        print(&r, &prices, a.days);
    }
    if scanner.files() == 0 {
        eprintln!("No logs of an AI coding tool from this time were found.");
    }
    if scanner.failed + scanner.unread() > 0 {
        eprintln!("Left out: {} files and {} lines that could not be read.", scanner.failed, scanner.unread());
    }
    ExitCode::SUCCESS
}

fn json(r: &Report, prices: &Prices) -> String {
    let sum = |s: &Sum| serde_json::json!({ "costUSD": s.cost, "tokens": s.tokens, "unpricedTokens": s.unpriced });
    let rows = |rows: &[Row]| {
        rows.iter().map(|r| {
            let mut v = sum(&r.sum);
            v["name"] = r.name.clone().into();
            v
        }).collect::<Vec<_>>()
    };
    let all = serde_json::json!({ "pricesAsOf": prices.as_of, "total": sum(&r.total), "days": rows(&r.days), "projects": rows(&r.projects), "models": rows(&r.models), "tools": rows(&r.tools) });
    serde_json::to_string_pretty(&all).unwrap_or_default()
}

fn print(r: &Report, prices: &Prices, days: u32) {
    for (title, rows) in [("Day", &r.days), ("Project", &r.projects), ("Model", &r.models), ("Tool", &r.tools)] {
        if days == 1 && title == "Day" {
            continue;
        }
        println!("{title:<34}{:>12}{:>12}", "Tokens", "Cost");
        for row in rows {
            println!("{:<34}{:>12}{:>12}", fit(&row.name, 33), short(row.sum.tokens), row.sum.cost_text());
        }
        println!();
    }
    println!("{:<34}{:>12}{:>12}", "Total", short(r.total.tokens), r.total.cost_text());
    println!("\nAn estimate at API prices of {}. On a subscription it is not your bill.", prices.as_of);
    if r.total.unpriced > 0 {
        println!("{} tokens are of models without a known price. They are not in the cost.", short(r.total.unpriced));
    }
}

fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.into();
    }
    text.chars().take(width - 3).chain("...".chars()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read_and_mistakes_are_named() {
        let read = |line: &str| args(line.split_whitespace().map(String::from));
        let a = read("month --json --utc").ok().unwrap();
        assert!(a.days == 30 && a.json && a.clock == Clock::Utc);
        assert_eq!(read("").ok().unwrap().days, 7);
        for bad in ["--days", "--days 0", "--days x", "--prices", "nonsense"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert_eq!(fit("a-very-long-name", 8), "a-ver...");
    }
}
