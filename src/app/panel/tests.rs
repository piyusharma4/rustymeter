use std::sync::OnceLock;

use rustymeter::limits::{Limit, Limits};
use rustymeter::report::{Recent, Report, Row, Sum};

use super::super::accounts::{State as Is, now};
use super::super::look;
use super::*;

fn numbers(projects: usize, tokens: u64) -> Numbers {
    let sum = Sum { cost: tokens as f64 / 1e6, tokens, unpriced: 0 };
    let row = |i: usize| Row { name: format!("p{i}"), sum };
    let report = Report { total: sum, projects: (0..projects).map(row).collect(), days: vec![Row { name: "2026-12-30".into(), sum }], ..Default::default() };
    let recent = |i: usize| Recent { name: format!("p{i}"), path: format!("C:\\p{i}"), tool: Tool::Claude, at: 1 };
    Numbers { reports: [report.clone(), report.clone(), report], as_of: "2026-12-30".into(), projects: (0..projects).map(recent).collect(), ..Default::default() }
}

fn look() -> &'static Look {
    static LOOK: OnceLock<Look> = OnceLock::new();
    LOOK.get_or_init(|| Look::plain(look::stamp()))
}

struct Given {
    numbers: Option<Numbers>,
    accounts: [Account; 2],
    settings: Settings,
    no_room: bool,
    lang: Lang,
}

impl Default for Given {
    fn default() -> Given {
        Given { numbers: Some(numbers(8, 5_000_000)), accounts: Default::default(), settings: Settings::default(), no_room: false, lang: Lang::En }
    }
}

/// Draws a page into a bitmap that nobody sees and gives back its parts.
fn parts(state: &State, g: &Given) -> Vec<(Area, Hit)> {
    use windows::Win32::Foundation::{HWND, RECT};
    use std::cell::RefCell;
    use std::mem::ManuallyDrop;
    // (never dropped: Direct2D's objects can hang a thread that is already ending)
    thread_local!(static CANVAS: RefCell<ManuallyDrop<Canvas>> = RefCell::new(ManuallyDrop::new(Canvas::new().unwrap())));
    let _turn = super::super::canvas::TURN.lock().unwrap_or_else(|p| p.into_inner());
    let page = Page { numbers: g.numbers.as_ref(), accounts: &g.accounts, settings: &g.settings, lang: g.lang, no_room: g.no_room, autostart: false, hotkey_taken: false };
    let mut hits = None;
    let at = RECT { left: 0, top: 0, right: WIDTH as i32, bottom: HEIGHT as i32 };
    // (there is no window to show it in, which is the only thing that may fail)
    let _ = CANVAS.with_borrow_mut(|c| {
        c.show(HWND::default(), at, |c| {
            hits = Some(draw(c, look(), state, &page, 1.0)?);
            Ok(())
        })
    });
    hits.expect("the page is drawn")
}

fn has(parts: &[(Area, Hit)], hit: Hit) -> bool {
    parts.iter().any(|p| p.1 == hit)
}

#[test]
fn every_part_of_every_page_is_inside_the_panel_in_every_language() {
    let busy = Account {
        here: true,
        state: Is::SignedIn,
        limits: Some(Limits { at: now(), list: vec![Limit { minutes: 300, used: 97.0, resets_at: Some(now() + 9000) }, Limit { minutes: 10_080, used: 61.0, resets_at: Some(now() + 90_000) }], plan: Some("Pro".into()) }),
        ..Default::default()
    };
    for (lang, code, _) in Lang::ALL {
        for tab in 0..4 {
            for (no_room, make_room) in [(false, false), (true, false), (true, true)] {
                let states = [Is::Missing, Is::Installing, Is::SignedOut, Is::SigningIn, Is::Key, Is::SignedIn, Is::Unknown];
                for state in states.into_iter().take(if tab == ACCOUNTS { 7 } else { 1 }) {
                    let mut g = Given { no_room, lang, accounts: [busy.clone(), Account { state, here: true, installer: true, ..Default::default() }], ..Default::default() };
                    (0..20).for_each(|i| _ = g.settings.add_shortcut(&format!("C:\\tool {i}.exe")));
                    for (a, hit) in parts(&State { tab, make_room, ..Default::default() }, &g) {
                        assert!(a.0 >= 0.0 && a.1 >= 0.0 && a.0 + a.2 <= WIDTH && a.1 + a.3 <= HEIGHT, "{code} {tab} {state:?} {hit:?} {a:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_point_finds_the_part_under_it() {
    let all = parts(&State::default(), &Given::default());
    assert_eq!(at(&all, PAD + 8.0, 20.0), Some(Hit::Tab(0)));
    assert_eq!(at(&all, RIGHT - 8.0, 20.0), Some(Hit::Tab(3)));
    assert_eq!(at(&all, PAD + 8.0, TOP + 60.0), Some(Hit::Period(0)));
    assert_eq!(at(&all, 1.0, 1.0), None);
    assert_eq!(all.iter().filter(|h| matches!(h.1, Hit::Row(_))).count(), usage::ROWS);
}

#[test]
fn scrolling_stops_at_both_ends_and_a_switch_starts_at_the_top() {
    let (mut s, n) = (State::default(), numbers(usage::ROWS + 2, 1));
    s.scroll(-1, &n);
    assert_eq!(s.first_row, 0);
    s.scroll(9, &n);
    assert_eq!(s.first_row, 2);
    assert!(s.press(Hit::Row(3)));
    assert_eq!(s.first_row, 2);
    assert!(s.press(Hit::Period(2)));
    assert_eq!((s.period, s.first_row), (2, 0));
    s.scroll(1, &numbers(3, 1));
    assert_eq!(s.first_row, 0);
    assert!(!s.press(Hit::Add), "that one does something outside the panel");
}

#[test]
fn the_keyboard_goes_round_and_passes_over_rows() {
    let all = parts(&State::default(), &Given::default());
    let mut s = State::default();
    s.step(&all, true);
    assert_eq!(s.focus, Some(Hit::View(2)));
    s.step(&all, false);
    assert_eq!(s.focus, Some(Hit::Tab(0)));
    s.step(&[], false);
    assert_eq!(s.focus, None);
}

#[test]
fn an_account_offers_the_one_step_that_comes_next() {
    let shown = |state: Is, live: bool, failed: bool, limits: Option<Limits>| {
        let account = Account { state, failed, limits, ..Default::default() };
        let g = Given { accounts: [account, Account::default()], settings: Settings { live_claude: live, ..Default::default() }, ..Default::default() };
        parts(&State { tab: ACCOUNTS, ..Default::default() }, &g).into_iter().map(|p| p.1).filter(|h| !matches!(h, Hit::Tab(_))).collect::<Vec<_>>()
    };
    let limits = || Some(Limits { at: now(), list: vec![Limit { minutes: 300, used: 5.0, resets_at: None }], plan: None });
    assert_eq!(shown(Is::Missing, false, false, None), [Hit::Site(Tool::Claude)], "without winget only its website");
    assert_eq!(shown(Is::Installing, false, false, None), []);
    assert_eq!(shown(Is::SignedOut, false, false, None), [Hit::SignIn(Tool::Claude)]);
    assert_eq!(shown(Is::SigningIn, false, false, None), []);
    assert_eq!(shown(Is::Key, true, false, None), []);
    assert_eq!(shown(Is::SignedIn, false, false, None), [Hit::Live(Tool::Claude)]);
    assert_eq!(shown(Is::SignedIn, true, true, None), [Hit::Again(Tool::Claude)]);
    assert_eq!(shown(Is::SignedIn, true, false, limits()), [Hit::Live(Tool::Claude)]);
    assert_eq!(shown(Is::SignedOut, true, false, limits()), [Hit::SignIn(Tool::Claude)]);
}

#[test]
fn a_tool_that_is_not_here_is_one_click_away_from_signing_in() {
    for not_installed in [false, true] {
        let g = Given { accounts: [Account::default(), Account { state: Is::Missing, installer: true, not_installed, ..Default::default() }], ..Default::default() };
        let all = parts(&State { tab: ACCOUNTS, ..Default::default() }, &g);
        assert!(has(&all, Hit::Install(Tool::Codex)) && has(&all, Hit::Site(Tool::Codex)));
    }
}

#[test]
fn quick_access_has_only_the_tools_that_are_here_and_ends_adding_when_full() {
    let state = State { tab: QUICK, ..Default::default() };
    let mut g = Given::default();
    let all = parts(&state, &g);
    assert!(!has(&all, Hit::Start(Tool::Claude)) && has(&all, Hit::Page(Tool::Claude)) && has(&all, Hit::Add) && has(&all, Hit::Folder(0)) && has(&all, Hit::Resume(0)));
    g.accounts[0].here = true;
    (0..20).for_each(|i| _ = g.settings.add_shortcut(&format!("C:\\{i}")));
    let all = parts(&state, &g);
    assert!(has(&all, Hit::Start(Tool::Claude)) && !has(&all, Hit::Add) && has(&all, Hit::Shortcut(7)));
}

#[test]
fn a_full_dock_is_told_with_a_way_out() {
    let mut s = State::default();
    let g = Given { no_room: true, ..Default::default() };
    assert!(has(&parts(&s, &g), Hit::MakeRoom(true)));
    s.press(Hit::MakeRoom(true));
    assert!(has(&parts(&s, &g), Hit::Above));
    s.press(Hit::Tab(0));
    assert!(!has(&parts(&s, &g), Hit::Above));
}

#[test]
fn the_fine_print_says_what_the_numbers_leave_out() {
    let mut n = numbers(1, 1_200_000);
    assert!(usage::fine_print(Lang::En, &n, false).contains("2026-12-30"));
    assert!(usage::fine_print(Lang::En, &n, true).starts_with('+'));
    n.own_prices_failed = true;
    assert!(usage::fine_print(Lang::En, &n, true).contains("prices.json"));
    assert_eq!((usage::day(Lang::En, "2026-12-30"), usage::day(Lang::En, "x")), ("Wed 30 Dec".into(), "x".into()));
    let text = usage::as_text(&n);
    assert!(text.starts_with("AI coding today: $1.20 (estimate at API prices), 1.20M tokens") && text.contains("- p0: $1.20"), "{text}");
}
