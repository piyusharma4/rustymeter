//! The capsule's content: a small sign, the number you chose, and what the number is. It comes in four sizes, for a Dock with less
//! and less room.

use windows::core::Result;

use super::canvas::{Align, Area, Canvas, Style};
use super::look::{Color, Look, Palette};

/// How much of it is shown. `ALL` goes from the fullest to the smallest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// Sign, number, and what it is under the number.
    Full,
    /// Sign and number in one line.
    Line,
    /// The number.
    Bare,
    Sign,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::Full, Fit::Line, Fit::Bare, Fit::Sign];
}

/// How near the end of a plan or a budget is.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub enum Tone {
    #[default]
    Calm,
    Near,
    Full,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Content {
    pub value: String,
    pub label: String,
    pub tone: Tone,
}

/// Lengths for a capsule 48 px high, which is the Dock's height at its usual size: the space at both ends, the sign, and the space
/// between the sign and the text.
const fn sizes(fit: Fit) -> (f32, f32, f32) {
    match fit {
        Fit::Full => (14.0, 18.0, 9.0),
        Fit::Line => (10.0, 14.0, 6.0),
        Fit::Bare => (9.0, 0.0, 0.0),
        Fit::Sign => (12.0, 20.0, 0.0),
    }
}

fn styles<'a>(look: &'a Look, unit: f32, fit: Fit, tone: Tone) -> (Style<'a>, Style<'a>) {
    // The Dock's height stays, so very large text would not fit on two lines.
    let size = unit * look.text.min(1.25);
    let big = if fit == Fit::Full { 13.5 } else { 13.0 };
    let value = Style { font: &look.font, size: big * size, bold: true, align: Align::Left, color: tone_color(&look.capsule, tone).unwrap_or(look.capsule.text) };
    (value, Style { size: 10.5 * size, bold: false, color: look.capsule.second, ..value })
}

pub fn tone_color(p: &Palette, tone: Tone) -> Option<Color> {
    match tone {
        Tone::Calm => None,
        Tone::Near => Some(p.near),
        Tone::Full => Some(p.full),
    }
}

/// The width of each size in `fits`, for a capsule of this height.
pub fn widths(c: &Canvas, look: &Look, content: &Content, height: i32, fits: &[Fit]) -> Vec<i32> {
    let unit = height as f32 / 48.0;
    let width = |fit: Fit| {
        let (pad, sign, space) = sizes(fit);
        let (big, small) = styles(look, unit, fit, content.tone);
        let text = match fit {
            Fit::Full => c.width(&content.value, &big).max(c.width(&content.label, &small)),
            Fit::Line | Fit::Bare => c.width(&content.value, &big),
            Fit::Sign => 0.0,
        };
        ((2.0 * pad + sign + space) * unit + text).ceil() as i32 + 1
    };
    fits.iter().map(|f| width(*f)).collect()
}

/// `joined`: the Dock's own bar is the background.
pub fn draw(c: &Canvas, look: &Look, content: &Content, fit: Fit, (width, height): (f32, f32), hover: bool, joined: bool) -> Result<()> {
    let unit = height / 48.0;
    let p = &look.capsule;
    let all = Area(0.0, 0.0, width, height);
    if joined {
        // (a pixel without any colour lets clicks through to the window behind)
        c.fill(all, height / 2.0, [0.0, 0.0, 0.0, 0.01])?;
    } else {
        c.fill(all, height / 2.0, p.back)?;
        c.outline(all, height / 2.0, p.border)?;
    }
    if hover {
        c.fill(all, height / 2.0, p.hover)?;
    }
    let (pad, size, space) = sizes(fit);
    if size > 0.0 {
        sign(c, Area(pad * unit, (height - size * unit) / 2.0, size * unit, size * unit), tone_color(p, content.tone).unwrap_or(p.accent))?;
    }
    let x = (pad + size + space) * unit;
    let (big, small) = styles(look, unit, fit, content.tone);
    let first = big.size * 1.3;
    match fit {
        Fit::Full => {
            let second = small.size * 1.3;
            let top = (height - first - second) / 2.0;
            c.text(&content.value, Area(x, top, width - x, first), &big)?;
            c.text(&content.label, Area(x, top + first, width - x, second), &small)
        }
        Fit::Line | Fit::Bare => c.text(&content.value, Area(x, (height - first) / 2.0, width - x, first), &big),
        Fit::Sign => Ok(()),
    }
}

/// Three rising bars, the same as in the logo.
pub fn sign(c: &Canvas, a: Area, color: Color) -> Result<()> {
    let bar = a.2 / 4.4;
    for (i, part) in [0.45, 0.72, 1.0].into_iter().enumerate() {
        let x = a.0 + i as f32 * bar * 1.7;
        let faded = [color[0], color[1], color[2], color[3] * (0.55 + 0.225 * i as f32)];
        c.fill(Area(x, a.1 + a.3 * (1.0 - part), bar, a.3 * part), bar / 2.0, faded)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_size_is_smaller_than_the_one_before() {
        let _turn = super::super::canvas::TURN.lock().unwrap_or_else(|p| p.into_inner());
        let c = Canvas::new().unwrap();
        let look = Look::plain(super::super::look::stamp());
        for (value, label) in [("$0.00", "AI today"), ("$1,234", "AI today"), ("61%", "5 hours")] {
            let content = Content { value: value.into(), label: label.into(), tone: Tone::Calm };
            for height in [38, 48, 96] {
                let w = widths(&c, &look, &content, height, &Fit::ALL);
                assert!(w[0] > w[1] && w[1] > w[2] && w[3] > height / 2, "{value} {height}: {w:?}");
            }
        }
    }
}
