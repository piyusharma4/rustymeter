//! Where the rustyfiles Dock is, and where the capsule goes beside it.
//!
//! The Dock tells add-ons nothing about its position, so its islands are found from outside: windows of `rustyfiles.exe` whose
//! region is a low rounded shape along the bottom or the top edge of the main monitor.
//!
//! The way of finding them (`find`, `on_edge`, `pick`) comes from DockPlay, copyright (c) 2026 the DockPlay authors, MIT licence
//! (see THIRD-PARTY-NOTICES.md). New here: making room for other add-ons' capsules.
//!
//! Limits: the main monitor, and a Dock at the bottom or the top.

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{COMPLEXREGION, GetMonitorInfoW, GetWindowRgnBox, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, NULLREGION};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::{BOOL, PWSTR};

/// One of the Dock's pieces: its rounded shape, and the whole window it may grow into under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Island {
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
    /// How far right the island to its left may reach (the monitor's left edge when there is none).
    pub limit: i32,
    pub at_top: bool,
    /// The bar behind all islands, when the user joined them into one.
    pub backdrop: Option<(HWND, RECT)>,
    /// Capsules of other add-ons in the same row.
    pub taken: Vec<RECT>,
}

const GAP: f32 = 8.0;

impl Dock {
    pub fn height(&self) -> i32 {
        self.clock.bottom - self.clock.top
    }

    /// The Dock's bar lies behind this place, so the capsule needs no background of its own.
    pub fn joined(&self, at: RECT) -> bool {
        self.backdrop.is_some_and(|(_, b)| b.left <= at.left && b.top <= at.top && b.right >= at.right && b.bottom >= at.bottom)
    }

    /// The capsule's place: left of the clock and of any other add-on's capsule, or a row further in when there is no room.
    pub fn place(&self, width: i32) -> RECT {
        let height = self.height();
        let gap = (GAP * height as f32 / 48.0).round() as i32;
        let beside = |mut right: i32, top: i32| {
            let at = |right: i32| RECT { left: right - width, top, right, bottom: top + height };
            // (each step passes one capsule, so there are no more steps than capsules)
            for _ in 0..=self.taken.len() {
                let here = at(right);
                let in_the_way = self.taken.iter().filter(|t| t.left < here.right + gap && t.right > here.left - gap && t.top < here.bottom && t.bottom > here.top);
                match in_the_way.map(|t| t.left).min() {
                    Some(left) => right = left - gap,
                    None => break,
                }
            }
            at(right)
        };
        let row = beside(self.clock.left - gap, self.clock.top);
        if row.left >= self.limit + gap {
            return row;
        }
        beside(self.clock.right, if self.at_top { self.clock.bottom + gap } else { self.clock.top - gap - height })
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
                    islands.push((pid, Island { glass, window, visible }));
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
    let limit = found.iter()
        .filter(|(p, i)| *p == pid && i.glass.right <= clock.glass.left && edge(i.glass).abs_diff(edge(clock.glass)) <= 1)
        .map(|(_, i)| i.window.right.min(clock.glass.left)).max();
    Some(Dock { pid, clock: clock.glass, visible: clock.visible, limit: limit.unwrap_or(mon.left), at_top, backdrop: None, taken: Vec::new() })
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
    /// The three islands as DockPlay's authors measured them on a 1920 x 1080 screen (rustyfiles 1.3.4).
    fn islands() -> Vec<(u32, Island)> {
        let i = |window: RECT, glass: RECT| (7, Island { glass, window, visible: true });
        vec![i(r(1656, 1027, 1922, 1089), r(1668, 1030, 1910, 1077)), i(r(695, 976, 1225, 1089), r(745, 1029, 1176, 1077)), i(r(-2, 1027, 182, 1089), r(10, 1030, 170, 1077))]
    }

    #[test]
    fn the_capsule_stands_left_of_the_clock() {
        let d = pick(&islands(), &MON).unwrap();
        assert_eq!((d.clock.left, d.limit, d.at_top), (1668, 1225, false));
        assert_eq!(d.place(100), r(1560, 1030, 1660, 1077));
    }

    #[test]
    fn it_makes_room_for_other_capsules() {
        let mut d = pick(&islands(), &MON).unwrap();
        d.taken = vec![r(1360, 1030, 1660, 1077)];
        assert_eq!(d.place(100).right, 1352);
        d.taken.push(r(1240, 1030, 1350, 1077));
        let above = d.place(100);
        assert_eq!((above.right, above.bottom), (1910, 1022), "no room is left in the row");
        d.taken.push(r(1800, 975, 1910, 1022));
        assert_eq!(d.place(100).right, 1792, "the row above has one too");
    }

    #[test]
    fn with_no_room_it_goes_above_the_clock_or_below_a_dock_at_the_top() {
        let mut d = pick(&islands(), &MON).unwrap();
        d.limit = 1600;
        assert_eq!(d.place(100), r(1810, 975, 1910, 1022));
        d.at_top = true;
        assert_eq!(d.place(100).top, 1085);
    }

    #[test]
    fn a_growing_tray_does_not_move_it() {
        let place = pick(&islands(), &MON).unwrap().place(100);
        for top in [1030, 1020, 991] {
            let glass = r(1630, top, 1910, 1077);
            let mut all = islands();
            all.push((7, Island { glass, window: glass, visible: true }));
            assert_eq!(pick(&all, &MON).unwrap().place(100), place);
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
        assert!(!d.joined(d.place(100)));
        d.backdrop = Some((HWND::default(), r(0, 1024, 1920, 1080)));
        assert!(d.joined(d.place(100)));
        d.limit = 1600;
        assert!(!d.joined(d.place(100)), "above the clock it stands alone");
    }
}
