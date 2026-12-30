//! The panel's few building blocks. Each part that can be pressed is noted while it is drawn, so the drawing and the pointer
//! can never disagree about where something is.

use std::cell::RefCell;

use rustymeter::lang::Lang;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::core::Result;

use super::super::canvas::{Align, Area, Canvas, Style};
use super::super::look::{Color, Look, Palette};
use super::{Hit, State};

pub struct Ui<'a> {
    pub c: &'a Canvas,
    pub look: &'a Look,
    pub lang: Lang,
    pub state: &'a State,
    pub unit: f32,
    hits: RefCell<Vec<(Area, Hit)>>,
}

impl<'a> Ui<'a> {
    pub fn new(c: &'a Canvas, look: &'a Look, lang: Lang, state: &'a State, unit: f32) -> Ui<'a> {
        Ui { c, look, lang, state, unit, hits: RefCell::default() }
    }

    /// What can be pressed and where, in the panel's own lengths.
    pub fn hits(self) -> Vec<(Area, Hit)> {
        self.hits.into_inner()
    }

    pub fn p(&self) -> &'a Palette {
        &self.look.panel
    }

    fn px(&self, a: Area) -> Area {
        Area(a.0 * self.unit, a.1 * self.unit, a.2 * self.unit, a.3 * self.unit)
    }

    pub fn style(&self, size: f32, bold: bool, align: Align, color: Color) -> Style<'a> {
        Style { font: &self.look.font, size: size * self.unit, bold, align, color }
    }

    pub fn fill(&self, a: Area, radius: f32, color: Color) -> Result<()> {
        self.c.fill(self.px(a), radius * self.unit, color)
    }

    pub fn outline(&self, a: Area, radius: f32, color: Color) -> Result<()> {
        self.c.outline(self.px(a), radius * self.unit, color)
    }

    pub fn text(&self, text: &str, a: Area, size: f32, bold: bool, align: Align, color: Color) -> Result<()> {
        self.c.text(text, self.px(a), &self.style(size, bold, align, color))
    }

    /// Text over several lines. Its height comes back in the panel's own lengths.
    pub fn paragraph(&self, text: &str, a: Area, size: f32, color: Color) -> Result<f32> {
        Ok(self.c.paragraph(text, self.px(a), &self.style(size, false, Align::Left, color))? / self.unit)
    }

    /// The width a text needs, in the panel's own lengths.
    pub fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        self.c.width(text, &self.style(size, bold, Align::Left, self.p().text)) / self.unit
    }

    /// Notes a part that can be pressed, and shows that the pointer or the keyboard is on it.
    pub fn press(&self, a: Area, radius: f32, hit: Hit) -> Result<()> {
        if self.state.hover == Some(hit) {
            self.fill(a, radius, self.p().hover)?;
        }
        if self.state.focus == Some(hit) {
            self.outline(a, radius, self.p().accent)?;
        }
        self.hits.borrow_mut().push((a, hit));
        Ok(())
    }

    /// Names side by side, one of them chosen.
    pub fn switch(&self, a: Area, names: &[&str], chosen: usize, hit: fn(usize) -> Hit) -> Result<()> {
        let p = self.p();
        self.fill(a, 8.0, p.card)?;
        self.outline(a, 8.0, p.border)?;
        // Each has the room its name needs and an equal part of what is left.
        let size = 12.0;
        let need: Vec<f32> = names.iter().map(|n| self.width(n, size, true) + 8.0).collect();
        let inside = a.2 - 6.0;
        let spare = (inside - need.iter().sum::<f32>()) / names.len() as f32;
        let mut x = a.0 + 3.0;
        for (i, name) in names.iter().enumerate() {
            let width = if spare > 0.0 { need[i] + spare } else { need[i] * inside / need.iter().sum::<f32>() };
            let part = Area(x, a.1 + 3.0, width, a.3 - 6.0);
            x += width;
            if i == chosen {
                self.fill(part, 6.0, p.accent)?;
            }
            self.press(part, 6.0, hit(i))?;
            self.text(name, part, size, i == chosen, Align::Center, if i == chosen { p.accent_text } else { p.text })?;
        }
        Ok(())
    }

    /// A button whose right edge is at `right`. The first of a page is filled with the accent. Where it begins comes back.
    pub fn button(&self, right: f32, y: f32, text: &str, main: bool, hit: Hit) -> Result<f32> {
        let p = self.p();
        let a = Area(right - self.width(text, 12.0, true) - 24.0, y, self.width(text, 12.0, true) + 24.0, 26.0);
        self.fill(a, 6.0, if main { p.accent } else { p.card })?;
        if !main {
            self.outline(a, 6.0, p.border)?;
        }
        self.press(a, 6.0, hit)?;
        self.text(text, a, 12.0, main, Align::Center, if main { p.accent_text } else { p.text })?;
        Ok(a.0)
    }

    pub fn toggle(&self, right: f32, y: f32, on: bool, hit: Hit) -> Result<()> {
        let p = self.p();
        let a = Area(right - 36.0, y, 36.0, 18.0);
        self.fill(a, 9.0, if on { p.accent } else { p.card })?;
        if !on {
            self.outline(a, 9.0, p.third)?;
        }
        let x = if on { a.0 + 21.0 } else { a.0 + 4.0 };
        self.fill(Area(x, y + 3.5, 11.0, 11.0), 5.5, if on { p.accent_text } else { p.second })?;
        self.press(Area(a.0 - 2.0, y - 2.0, 40.0, 22.0), 11.0, hit)
    }

    pub fn bar(&self, a: Area, part: f32, color: Color) -> Result<()> {
        self.fill(a, a.3 / 2.0, self.p().hover)?;
        if part > 0.0 {
            self.fill(Area(a.0, a.1, (a.2 * part.min(1.0)).max(a.3), a.3), a.3 / 2.0, color)?;
        }
        Ok(())
    }

    /// `9:30 PM` or `21:30`, as Windows writes it here. With the weekday in the days that come, and else with the date.
    pub fn when(&self, seconds: i64) -> String {
        use chrono::{DateTime, Local, Timelike};
        let Some(t) = DateTime::from_timestamp(seconds, 0).map(|t| t.with_timezone(&Local)) else { return String::new() };
        let time = SYSTEMTIME { wHour: t.hour() as u16, wMinute: t.minute() as u16, wYear: 2026, wMonth: 1, wDay: 1, ..Default::default() };
        let mut text = [0u16; 40];
        let n = unsafe { GetTimeFormatEx(windows::core::PCWSTR::null(), TIME_NOSECONDS, Some(&time), windows::core::PCWSTR::null(), Some(&mut text)) };
        // (with the zero at its end)
        let clock = if n > 1 { String::from_utf16_lossy(&text[..n as usize - 1]) } else { t.format("%H:%M").to_string() };
        let (day, today) = (t.date_naive(), Local::now().date_naive());
        match (day - today).num_days() {
            0 => clock,
            1..=6 => format!("{} {clock}", self.lang.weekday(day)),
            _ => format!("{} {clock}", self.lang.day(day)),
        }
    }
}
