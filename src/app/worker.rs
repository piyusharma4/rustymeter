//! Reads the logs on a thread of its own and adds them up.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};

use rustymeter::Tool;
use rustymeter::price::Prices;
use rustymeter::report::{Clock, recent, report};
use rustymeter::scan::{Roots, Scanner};

use super::Numbers;
use super::accounts::TOOLS;

pub enum Ask {
    /// Look at the logs now.
    Look,
}

/// Whether the capsule or the panel is on the screen.
static WATCHED: AtomicBool = AtomicBool::new(false);

pub fn watched() -> bool {
    WATCHED.load(Relaxed)
}

pub fn set_watched(on: bool) {
    WATCHED.store(on, Relaxed);
}

/// Your own prices: `%APPDATA%\rustymeter\prices.json`. The program reads it when it is there and never writes it.
fn own_prices() -> Option<PathBuf> {
    Some(rustymeter::settings::folder()?.join("prices.json"))
}

fn prices() -> (Prices, bool) {
    let Some(own) = own_prices().and_then(|p| std::fs::read_to_string(p).ok()) else { return (Prices::built_in(), false) };
    // (Notepad can put a mark before the text)
    match Prices::built_in().with(own.trim_start_matches('\u{feff}')) {
        Ok(p) => (p, false),
        Err(_) => (Prices::built_in(), true),
    }
}

/// `tell` gets the numbers each time they changed. The thread ends when the sender is dropped.
pub fn start(tell: impl Fn(Numbers) + Send + 'static) -> Sender<Ask> {
    let (ask, asked) = channel();
    std::thread::spawn(move || {
        let mut scanner = Scanner::new(Roots::usual(), 30);
        let mut last: Option<(chrono::NaiveDate, Option<SystemTime>)> = None;
        loop {
            let changed = scanner.refresh();
            // A new day or an edited price file changes the numbers without a new log line.
            let now = (Clock::Local.today(), own_prices().and_then(|p| std::fs::metadata(p).ok()?.modified().ok()));
            if changed || last != Some(now) {
                last = Some(now);
                let (prices, own_prices_failed) = prices();
                let events = scanner.events();
                let over = |days| report(&events, &prices, Clock::Local, now.0, days);
                // Folders that are gone, or that only the log's folder name tells of, are no use to go back to.
                let mut projects = recent(&events);
                projects.retain(|p| std::path::Path::new(&p.path).is_dir());
                projects.truncate(12);
                tell(Numbers {
                    reports: [over(1), over(7), over(30)],
                    folders: TOOLS.into_iter().flat_map(|t| scanner.folders(t)).collect(),
                    newest: Tool::ALL.into_iter().filter_map(|t| scanner.newest(t)).max(),
                    projects,
                    codex_limits: scanner.codex_limits(),
                    as_of: prices.as_of.clone(),
                    own_prices_failed,
                });
            }
            // Behind a full-screen program nobody sees the numbers, so the logs rest too.
            let pause = if watched() { 15 } else { 300 };
            match asked.recv_timeout(Duration::from_secs(pause)) {
                Ok(Ask::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    ask
}
