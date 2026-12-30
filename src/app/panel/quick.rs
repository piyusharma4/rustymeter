//! Quick access: the tools, their usage pages, your own shortcuts and the projects you worked on last.

use rustymeter::Tool;
use windows::core::Result;

use super::super::accounts::TOOLS;
use super::super::canvas::{Align, Area};
use super::ui::Ui;
use super::{HEIGHT, Hit, INNER, PAD, Page, RIGHT, TOP};

const TILE_WIDTH: f32 = INNER / 4.0;
const TILE: f32 = 66.0;
const ROW: f32 = 34.0;

/// The tiles in their order: name, letter and what a press does.
fn tiles(ui: &Ui, page: &Page) -> Vec<(String, Hit)> {
    let l = ui.lang;
    let mut all: Vec<(String, Hit)> = TOOLS.into_iter().filter(|t| page.accounts[*t as usize].here).map(|t| (t.name().to_string(), Hit::Start(t))).collect();
    all.push((l.t("Claude usage").into(), Hit::Page(Tool::Claude)));
    all.push((l.t("ChatGPT usage").into(), Hit::Page(Tool::Codex)));
    all.extend(page.settings.shortcuts.iter().enumerate().map(|(i, s)| (s.name.clone(), Hit::Shortcut(i))));
    if page.settings.shortcuts.len() < rustymeter::settings::MOST_SHORTCUTS {
        all.push((l.t("Add").into(), Hit::Add));
    }
    all
}

pub fn draw(ui: &Ui, page: &Page) -> Result<()> {
    let (p, l) = (ui.p(), ui.lang);
    let tiles = tiles(ui, page);
    for (i, (name, hit)) in tiles.iter().enumerate() {
        let a = Area(PAD + (i % 4) as f32 * TILE_WIDTH, TOP + (i / 4) as f32 * TILE, TILE_WIDTH, TILE - 4.0);
        ui.press(a, 8.0, *hit)?;
        let icon = Area(a.0 + (a.2 - 34.0) / 2.0, a.1 + 5.0, 34.0, 34.0);
        let own = matches!(hit, Hit::Shortcut(_));
        ui.fill(icon, 9.0, if own { p.accent } else { p.card })?;
        ui.outline(icon, 9.0, p.border)?;
        let (sign, size) = match hit {
            Hit::Start(_) => (">_".to_string(), 14.0),
            Hit::Page(_) => ("%".into(), 16.0),
            Hit::Add => ("+".into(), 20.0),
            _ => (name.chars().next().unwrap_or('?').to_uppercase().collect(), 16.0),
        };
        ui.text(&sign, icon, size, true, Align::Center, if own { p.accent_text } else { p.accent })?;
        ui.text(name, Area(a.0, a.1 + 42.0, a.2, 16.0), 10.0, false, Align::Center, p.text)?;
    }
    let mut y = TOP + tiles.len().div_ceil(4) as f32 * TILE + 4.0;
    let bottom = HEIGHT - 30.0;
    let projects = page.numbers.map_or(&[][..], |n| &n.projects);
    if y + 20.0 + ROW <= bottom {
        ui.text(l.t("Recent projects"), Area(PAD, y, INNER, 18.0), 12.0, true, Align::Left, p.second)?;
        y += 21.0;
        if projects.is_empty() {
            ui.paragraph(l.t("Folders you use with Claude Code or Codex come here."), Area(PAD, y, INNER, 40.0), 11.5, p.third)?;
        }
    }
    for (i, project) in projects.iter().enumerate() {
        if y + ROW > bottom {
            break;
        }
        ui.press(Area(PAD - 6.0, y, INNER - 34.0, ROW - 2.0), 6.0, Hit::Folder(i))?;
        ui.text(&project.name, Area(PAD, y + 1.0, INNER - 46.0, 17.0), 12.5, false, Align::Left, p.text)?;
        ui.text(&project.path, Area(PAD, y + 16.0, INNER - 46.0, 14.0), 10.5, false, Align::Left, p.third)?;
        let go = Area(RIGHT - 32.0, y + 3.0, 34.0, 26.0);
        ui.fill(go, 6.0, p.card)?;
        ui.outline(go, 6.0, p.border)?;
        ui.press(go, 6.0, Hit::Resume(i))?;
        ui.text(">_", go, 12.0, true, Align::Center, p.accent)?;
        y += ROW;
    }
    ui.text(l.t("Or drop a file or folder on the capsule."), Area(PAD, HEIGHT - 25.0, INNER, 15.0), 11.0, false, Align::Left, p.third)
}
