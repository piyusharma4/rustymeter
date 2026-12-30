//! Where the rustyfiles Dock is, and where the capsule goes beside it.
//!
//! The Dock tells add-ons nothing about its position, so its islands are found from outside: windows of `rustyfiles.exe` whose
//! region is a low rounded shape along the bottom or the top edge of the main monitor.
//!
//! The way of finding them (`find`, `on_edge`, `pick`) comes from DockPlay, copyright (c) 2026 the DockPlay authors, MIT licence
//! (see THIRD-PARTY-NOTICES.md). New here: both free strips of the Dock, sizes that shrink to fit, and room for other add-ons'
//! capsules.
//!
//! Limits: the main monitor, and a Dock at the bottom or the top.

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{COMPLEXREGION, GetMonitorInfoW, GetWindowRgnBox, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, NULLREGION};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::{BOOL, PWSTR};

use rustymeter::settings::Place;

/// One of the Dock's pieces: its rounded shape, and the whole window it may grow into under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Island {
    hwnd: HWND,
    glass: RECT,
    window: RECT,
    visible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    pub pid: u32,
    /// The island with the clock.
    pub clock: RECT,
    pub visible: bool,
    /// The island with the apps: its shape at this moment and the whole window it may grow into.
    apps: Option<Island>,
    /// Where the strip left of the apps begins: the right edge of the island with Start, or the monitor's edge.
    left: i32,
    pub at_top: bool,
    /// The bar behind all islands, when the user joined them into one.
    pub backdrop: Option<(HWND, RECT)>,
    /// Capsules of other add-ons in the same row.
    pub taken: Vec<RECT>,
}

/// The two free strips of the Dock: between the apps and the clock, and between Start and the apps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Clock,
    Start,
}

const GAP: f32 = 8.0;

impl Dock {
    pub fn height(&self) -> i32 {
        self.clock.bottom - self.clock.top
    }

    fn gap(&self) -> i32 {
        (GAP * self.height() as f32 / 48.0).round() as i32
    }

    /// The island with the apps. The capsule stays below it, so icons that grow under the pointer pass over the capsule.
    pub fn apps(&self) -> Option<HWND> {
        self.apps.map(|a| a.hwnd)
    }

    /// The Dock's bar lies behind this place, so the capsule needs no background of its own.
    pub fn joined(&self, at: RECT) -> bool {
        self.backdrop.is_some_and(|(_, b)| b.left <= at.left && b.top <= at.top && b.right >= at.right && b.bottom >= at.bottom)
    }

    /// Whether the pointer is where the apps' icons grow under it. Their island is wider for that time, which is no reason to move.
    pub fn grows_under(&self, p: POINT) -> bool {
        self.apps.is_some_and(|a| (a.window.left..a.window.right).contains(&p.x) && (a.window.top..a.window.bottom).contains(&p.y))
    }

    /// A place in one strip, or `None` when that much does not fit.
    fn spot(&self, side: Side, width: i32) -> Option<RECT> {
        let gap = self.gap();
        let (top, bottom) = (self.clock.top, self.clock.bottom);
        let at = |left: i32| RECT { left, top, right: left + width, bottom };
        let (mut left, step) = match side {
            Side::Clock => (self.clock.left - gap - width, -1),
            Side::Start => (self.left + gap, 1),
        };
        // (each turn passes one capsule, so there are no more turns than capsules)
        for _ in 0..=self.taken.len() {
            let here = at(left);
            let in_the_way = || self.taken.iter().filter(|t| t.left < here.right + gap && t.right > here.left - gap && t.top < bottom && t.bottom > top);
            let next = if step < 0 { in_the_way().map(|t| t.left - gap - width).min() } else { in_the_way().map(|t| t.right + gap).max() };
            match next {
                Some(l) => left = l,
                None => break,
            }
        }
        let fits = match (side, self.apps) {
            (Side::Clock, Some(a)) => left >= a.glass.right + gap,
            (Side::Clock, None) => left >= self.left + gap,
            (Side::Start, Some(a)) => left + width + gap <= a.glass.left,
            // (without an island of apps there is only one strip)
            (Side::Start, None) => false,
        };
        fits.then(|| at(left))
    }

    /// The place of the capsule and which of its sizes goes there: `widths` begins with the fullest, the last is only the sign.
    /// By the clock it shrinks before it goes to the other strip, but a number by Start is worth more than a bare sign by the clock.
    pub fn place(&self, widths: &[i32], wanted: Place) -> Option<(usize, RECT)> {
        let sides: &[Side] = match wanted {
            Place::Auto => &[Side::Clock, Side::Start],
            Place::Clock => &[Side::Clock],
            Place::Start => &[Side::Start],
        };
        let words = widths.len().saturating_sub(1);
        for sizes in [0..words, words..widths.len()] {
            for side in sides {
                for size in sizes.clone() {
                    if let Some(at) = self.spot(*side, widths[size]) {
                        return Some((size, at));
                    }
                }
            }
        }
        None
    }

    /// Outside the Dock, by its clock. Only for those who asked for it: a capsule here covers the window behind it.
    pub fn above(&self, width: i32) -> RECT {
        let (height, gap) = (self.height(), self.gap());
        let top = if self.at_top { self.clock.bottom + gap } else { self.clock.top - gap - height };
        let mut right = self.clock.right;
        for _ in 0..=self.taken.len() {
            let in_the_way = self.taken.iter().filter(|t| t.left < right + gap && t.right > right - width - gap && t.top < top + height && t.bottom > top);
            match in_the_way.map(|t| t.left).min() {
                Some(left) => right = left - gap,
                None => break,
            }
        }
        RECT { left: right - width, top, right, bottom: top + height }
    }
}

pub fn find() -> Option<Dock> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe extern "system" fn each(h: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut windows as isize));
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool() {
            return None;
        }
        let (mut islands, mut backdrops, mut others) = (Vec::new(), Vec::new(), Vec::new());
        for h in windows {
            let mut window = RECT::default();
            if GetWindowRect(h, &mut window).is_err() {
                continue;
            }
            let visible = IsWindowVisible(h).as_bool();
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let shape = || {
                let mut region = RECT::default();
                (GetWindowRgnBox(h, &mut region), region)
            };
            let class = class(h);
            if class == "GPUI::Window" {
                let (kind, region) = shape();
                let glass = shifted(region, window);
                if kind == COMPLEXREGION && on_edge(&glass, &info.rcMonitor, GetDpiForWindow(h) as f32 / 96.0) && is_rustyfiles(pid) {
                    islands.push((pid, Island { hwnd: h, glass, window, visible }));
                }
            } else if class.starts_with("rustyfiles.DockBackdrop") {
                let (kind, region) = shape();
                if visible && kind != NULLREGION {
                    backdrops.push((pid, h, if kind.0 == 0 { window } else { shifted(region, window) }));
                }
            } else if visible && pid != GetCurrentProcessId() {
                let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                let floating = WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
                if style & floating == floating && !cloaked(h) {
                    others.push((pid, window));
                }
            }
        }
        let mut dock = pick(&islands, &info.rcMonitor)?;
        let clock = dock.clock;
        dock.backdrop = backdrops.into_iter()
            .find(|&(pid, _, b)| pid == dock.pid && b.top <= clock.top && b.bottom >= clock.bottom && b.left < clock.left && b.right >= clock.right)
            .map(|(_, h, b)| (h, b));
        dock.taken = others.into_iter().filter(|(pid, w)| *pid != dock.pid && is_capsule(w, &clock)).map(|(_, w)| w).collect();
        Some(dock)
    }
}

fn shifted(region: RECT, window: RECT) -> RECT {
    RECT { left: window.left + region.left, top: window.top + region.top, right: window.left + region.right, bottom: window.top + region.bottom }
}

/// Whether this shape is an island at rest: low, and along the monitor's bottom or top edge. (An open panel is taller, a preview is higher up.)
fn on_edge(g: &RECT, mon: &RECT, scale: f32) -> bool {
    let near = |a: i32, b: i32| ((a - b).abs() as f32) <= 16.0 * scale;
    let height = (g.bottom - g.top) as f32;
    g.left >= mon.left && g.right <= mon.right && height >= 20.0 * scale && height <= 110.0 * scale && (near(g.bottom, mon.bottom) || near(g.top, mon.top))
}

/// Whether another program's floating window is a capsule like this one: about as high as the clock's island and not very wide.
fn is_capsule(w: &RECT, clock: &RECT) -> bool {
    let (width, height, island) = (w.right - w.left, w.bottom - w.top, clock.bottom - clock.top);
    height * 2 >= island && height * 2 <= island * 3 && width >= island / 2 && width <= island * 16
}

fn pick(found: &[(u32, Island)], mon: &RECT) -> Option<Dock> {
    let &(pid, outermost) = found.iter().max_by_key(|(_, i)| i.glass.right)?;
    let at_top = outermost.glass.top - mon.top < mon.bottom - outermost.glass.bottom;
    let edge = |g: RECT| if at_top { g.top } else { g.bottom };
    // The tray that grows out of the clock is a window of its own at the same corner. The clock's row stays, so the smallest one is it.
    let &(_, clock) = found.iter()
        .filter(|(p, i)| *p == pid && i.glass.right.abs_diff(outermost.glass.right) <= 1 && edge(i.glass).abs_diff(edge(outermost.glass)) <= 1)
        .min_by_key(|(_, i)| (!i.visible, i.glass.bottom - i.glass.top, i.glass.right - i.glass.left))?;
    // What stands left of the clock in its row: the apps next to it and, unless the user merged the two, Start. (The islands can be
    // of different heights, but they rest on the same edge. In the middle of an animation the apps can reach over the clock.)
    let mut row: Vec<Island> = found.iter()
        .filter(|(p, i)| *p == pid && i.glass.left < clock.glass.left && i.glass.right + 1 < clock.glass.right && edge(i.glass).abs_diff(edge(clock.glass)) <= 1)
        .map(|(_, i)| *i).collect();
    row.sort_by_key(|i| i.glass.right);
    let apps = row.pop();
    let left = row.last().map_or(mon.left, |i| i.glass.right);
    Some(Dock { pid, clock: clock.glass, visible: clock.visible, apps, left, at_top, backdrop: None, taken: Vec::new() })
}

pub fn class(h: HWND) -> String {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) } as usize;
    String::from_utf16_lossy(&class[..n])
}

/// Shown as far as Windows says, but kept off the screen by it (on another virtual desktop, say).
fn cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) }.is_ok() && cloaked != 0
}

fn is_rustyfiles(pid: u32) -> bool {
    program(pid).is_some_and(|p| p.to_lowercase().ends_with("\\rustyfiles.exe"))
}

/// The path of a process's program.
pub fn program(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&path[..n as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    fn island(window: RECT, glass: RECT) -> (u32, Island) {
        (7, Island { hwnd: HWND::default(), glass, window, visible: true })
    }
    /// The three islands as DockPlay's authors measured them on a 1920 x 1080 screen (rustyfiles 1.3.4).
    fn islands() -> Vec<(u32, Island)> {
        vec![
            island(r(1656, 1027, 1922, 1089), r(1668, 1030, 1910, 1077)),
            island(r(695, 976, 1225, 1089), r(745, 1029, 1176, 1077)),
            island(r(-2, 1027, 182, 1089), r(10, 1030, 170, 1077)),
        ]
    }
    /// A small laptop, measured from a user's screenshot (1366 x 768): 102 px are free by the clock and 176 by Start.
    fn laptop(apps_right: i32) -> Dock {
        let all = [
            island(r(1036, 726, 1368, 780), r(1047, 729, 1360, 767)),
            island(r(420 - 45, 680, apps_right + 45, 780), r(420, 729, apps_right, 767)),
            island(r(0, 726, 256, 780), r(10, 729, 244, 767)),
        ];
        pick(&all, &r(0, 0, 1366, 768)).unwrap()
    }
    /// The capsule's widths at that Dock's height.
    const WIDTHS: [i32; 4] = [80, 62, 44, 38];

    #[test]
    fn the_capsule_stands_left_of_the_clock() {
        let d = pick(&islands(), &MON).unwrap();
        assert_eq!((d.clock.left, d.left, d.at_top), (1668, 170, false));
        assert_eq!(d.place(&[100, 48], Place::Auto), Some((0, r(1560, 1030, 1660, 1077))));
        assert_eq!(d.place(&[100, 48], Place::Start), Some((0, r(178, 1030, 278, 1077))));
    }

    #[test]
    fn it_shrinks_with_the_gap_then_goes_to_start_and_never_onto_the_dock() {
        let mut before = 0;
        let mut seen = Vec::new();
        for apps_right in 900..1047 {
            let d = laptop(apps_right);
            let (size, at) = d.place(&WIDTHS, Place::Auto).unwrap();
            let free = |a: RECT| a.right <= d.clock.left && a.left >= apps_right || a.left >= 244 && a.right <= 420;
            assert!(free(at) && at.top == d.clock.top && at.bottom == d.clock.bottom, "{apps_right}: {at:?}");
            if at.left > 420 {
                assert!(size >= before, "it does not grow while the gap gets smaller");
                before = size;
            }
            if seen.last() != Some(&(size, at.left > 420)) {
                seen.push((size, at.left > 420));
            }
        }
        assert_eq!(seen, [(0, true), (1, true), (2, true), (0, false)], "smaller and smaller by the clock, then whole by Start");
        // the screenshot itself: the whole capsule fits where 0.1.0 went above the Dock
        assert_eq!(laptop(945).place(&WIDTHS, Place::Auto), Some((0, r(961, 729, 1041, 767))));
    }

    #[test]
    fn a_strip_the_user_chose_is_the_only_one() {
        assert_eq!(laptop(1000).place(&WIDTHS, Place::Clock).map(|p| p.0), None);
        assert_eq!(laptop(990).place(&WIDTHS, Place::Clock).map(|p| p.0), Some(2));
        assert_eq!(laptop(994).place(&WIDTHS, Place::Clock).map(|p| p.0), Some(3), "only the sign");
    }

    #[test]
    fn a_dock_that_is_full_has_no_place() {
        let mut d = laptop(1060);
        d.left = 400;
        assert_eq!(d.place(&WIDTHS, Place::Auto), None);
        let above = d.above(80);
        assert_eq!((above.right, above.bottom), (1360, 723), "asked for, it goes above");
        d.at_top = true;
        assert_eq!(d.above(80).top, 773);
    }

    #[test]
    fn start_merged_with_the_apps_leaves_the_screens_edge() {
        let mut all = islands();
        all.pop();
        let d = pick(&all, &MON).unwrap();
        assert_eq!(d.left, 0);
        assert_eq!(d.place(&[100, 48], Place::Start), Some((0, r(8, 1030, 108, 1077))));
        all.pop();
        let d = pick(&all, &MON).unwrap();
        assert!(d.apps.is_none() && d.place(&[100, 48], Place::Auto).is_some() && d.place(&[100, 48], Place::Start).is_none());
    }

    #[test]
    fn it_makes_room_for_other_capsules() {
        let mut d = pick(&islands(), &MON).unwrap();
        d.taken = vec![r(1360, 1030, 1660, 1077)];
        assert_eq!(d.place(&[100, 48], Place::Clock).unwrap().1.right, 1352);
        d.taken.push(r(1240, 1030, 1350, 1077));
        assert_eq!(d.place(&[100, 48], Place::Clock), Some((1, r(1184, 1030, 1232, 1077))), "only the sign fits between them");
        assert_eq!(d.place(&[100, 49], Place::Clock), None);
        d.taken.push(r(178, 1030, 300, 1077));
        assert_eq!(d.place(&[100, 48], Place::Auto), Some((0, r(308, 1030, 408, 1077))), "by Start, right of the one there");
        d.taken.push(r(1800, 975, 1910, 1022));
        assert_eq!(d.above(100).right, 1792);
    }

    #[test]
    fn a_growing_tray_does_not_move_it() {
        let place = pick(&islands(), &MON).unwrap().place(&[100, 48], Place::Auto);
        for top in [1030, 1020, 991] {
            let glass = r(1630, top, 1910, 1077);
            let mut all = islands();
            all.push(island(glass, glass));
            assert_eq!(pick(&all, &MON).unwrap().place(&[100, 48], Place::Auto), place);
        }
    }

    #[test]
    fn panels_previews_and_big_windows_are_told_apart_from_islands_and_capsules() {
        assert!(on_edge(&r(1668, 1030, 1910, 1077), &MON, 1.0));
        assert!(!on_edge(&r(1459, 476, 1909, 1076), &MON, 1.0), "an open panel");
        assert!(!on_edge(&r(1587, 900, 1790, 938), &MON, 1.0), "a tooltip higher up");
        assert!(pick(&[], &MON).is_none());
        let clock = r(1668, 1030, 1910, 1077);
        assert!(is_capsule(&r(1360, 1030, 1660, 1077), &clock));
        assert!(!is_capsule(&r(0, 0, 1920, 1080), &clock), "an overlay over the whole screen");
        assert!(!is_capsule(&r(0, 1030, 1920, 1077), &clock), "a bar over the whole width");
    }

    #[test]
    fn the_capsule_has_no_background_only_when_the_docks_bar_is_behind_all_of_it() {
        let mut d = pick(&islands(), &MON).unwrap();
        let (_, at) = d.place(&[100, 48], Place::Auto).unwrap();
        assert!(!d.joined(at));
        d.backdrop = Some((HWND::default(), r(0, 1024, 1920, 1080)));
        assert!(d.joined(at));
        assert!(!d.joined(d.above(100)), "above the clock it stands alone");
    }
}
