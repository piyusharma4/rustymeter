//! The capsule's content: a small sign, today's cost, and what the number is.

use windows::core::Result;

use super::canvas::{Align, Area, Canvas, Style};
use super::look::Look;

/// Lengths for a capsule 48 px high, which is the Dock's height at its usual size.
const PAD: f32 = 14.0;
const SIGN: f32 = 18.0;
const SPACE: f32 = 9.0;

const LABEL: &str = "AI today";

fn styles(look: &Look, unit: f32) -> (Style<'_>, Style<'_>) {
    // The Dock's height stays, so very large text would not fit on two lines.
    let size = unit * look.text.min(1.25);
    let cost = Style { font: &look.font, size: 13.5 * size, bold: true, align: Align::Left, color: look.capsule.text };
    (cost, Style { size: 10.5 * size, bold: false, color: look.capsule.second, ..cost })
}

pub fn width(c: &Canvas, look: &Look, cost: &str, height: i32) -> i32 {
    let unit = height as f32 / 48.0;
    let (big, small) = styles(look, unit);
    ((2.0 * PAD + SIGN + SPACE) * unit + c.width(cost, &big).max(c.width(LABEL, &small))).ceil() as i32 + 1
}

/// `joined`: the Dock's own bar is the background.
pub fn draw(c: &Canvas, look: &Look, cost: &str, (width, height): (f32, f32), hover: bool, joined: bool) -> Result<()> {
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
    sign(c, Area(PAD * unit, (height - SIGN * unit) / 2.0, SIGN * unit, SIGN * unit), p.accent)?;
    let x = (PAD + SIGN + SPACE) * unit;
    let (big, small) = styles(look, unit);
    let (first, second) = (big.size * 1.3, small.size * 1.3);
    let top = (height - first - second) / 2.0;
    c.text(cost, Area(x, top, width - x, first), &big)?;
    c.text(LABEL, Area(x, top + first, width - x, second), &small)
}

/// Three rising bars, the same as in the logo.
pub fn sign(c: &Canvas, a: Area, color: [f32; 4]) -> Result<()> {
    let bar = a.2 / 4.4;
    for (i, part) in [0.45, 0.72, 1.0].into_iter().enumerate() {
        let x = a.0 + i as f32 * bar * 1.7;
        let faded = [color[0], color[1], color[2], color[3] * (0.55 + 0.225 * i as f32)];
        c.fill(Area(x, a.1 + a.3 * (1.0 - part), bar, a.3 * part), bar / 2.0, faded)?;
    }
    Ok(())
}
