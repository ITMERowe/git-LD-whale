//! A battle-menu overlay over the bottom of the top-view whale, so the whale swims behind it:
//! a status panel (name, level from contributions, HP as days with contributions, EXP toward
//! the next level) and a move panel listing the repos committed to most. The cursor steps
//! through the moves; beside them are the selected repo's commit count and language.

use fontdue::{Font, FontSettings};

use crate::coat::parse_hex_color;
use crate::history::AccountSnapshot;
use crate::hud::{text_width, Canvas};

/// Press Start 2P (SIL Open Font License, see `assets/PressStart2P-OFL.txt`), an 8-bit font drawn
/// at multiples of 8 pixels so every glyph pixel lands on whole pixels.
static PIXEL_FONT: &[u8] = include_bytes!("../assets/PressStart2P.ttf");
const BIG: f32 = 16.0;
const SMALL: f32 = 8.0;

/// Panels: a light card with a dark frame, a colored inner rim and a hard drop shadow.
const CARD: [u8; 3] = [244, 240, 228];
const FRAME: [u8; 3] = [36, 41, 51];
const RIM: [u8; 3] = [158, 124, 255];
const SHADOW: [u8; 3] = [8, 10, 14];
const INK: [u8; 3] = [40, 44, 52];
const INK_SOFT: [u8; 3] = [112, 116, 128];
const BAR_TRACK: [u8; 3] = [196, 190, 176];
const HP_HIGH: [u8; 3] = [56, 190, 86];
const HP_MID: [u8; 3] = [232, 176, 32];
const HP_LOW: [u8; 3] = [232, 72, 64];
const EXP: [u8; 3] = [64, 144, 240];
const LABEL_TEXT: [u8; 3] = [255, 214, 80];
/// The highest level.
const MAX_LEVEL: u64 = 100;

/// Contributions where `level` starts: level³ / 8, rounded (0, 1, 3, 8, 16, ... 125,000).
fn level_floor(level: u64) -> u64 {
    (level.pow(3) + 4) / 8
}

/// One overlay per cursor position (one per move, at least one), each a full `w` x `h` RGBA
/// frame at export size whose transparent pixels let the whale show through.
pub fn render_battle_overlays(
    snapshot: &AccountSnapshot,
    name: &str,
    w: u32,
    h: u32,
) -> Vec<Vec<[u8; 4]>> {
    let font = Font::from_bytes(PIXEL_FONT, FontSettings::default()).expect("bundled font parses");
    let positions = snapshot.top_repos.len().clamp(1, 4);
    (0..positions)
        .map(|selected| draw_overlay(&font, snapshot, name, selected, w, h))
        .collect()
}

/// The level (1 to 100) and how far it is toward the next one, from 0 to 1.
fn level_progress(contributions: u64) -> (u64, f32) {
    let level = (1..=MAX_LEVEL)
        .take_while(|&l| level_floor(l) <= contributions)
        .count() as u64;
    if level == MAX_LEVEL {
        return (level, 1.0);
    }
    let (floor, next) = (level_floor(level), level_floor(level + 1));
    (
        level,
        (contributions - floor) as f32 / (next - floor) as f32,
    )
}

/// Fill a rounded rectangle, with a `border`-wide edge in `edge`, or only the edge when `fill`
/// is `None`.
fn panel(
    cv: &mut Canvas,
    rect: (f32, f32, f32, f32),
    radius: f32,
    border: f32,
    fill: Option<[u8; 3]>,
    edge: [u8; 3],
) {
    panel_corners(cv, rect, [radius; 4], border, fill, edge);
}

/// `panel` with its own radius per corner: top left, top right, bottom right, bottom left.
fn panel_corners(
    cv: &mut Canvas,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    radii: [f32; 4],
    border: f32,
    fill: Option<[u8; 3]>,
    edge: [u8; 3],
) {
    let (cx, cy, hw, hh) = (
        (x0 + x1) / 2.0,
        (y0 + y1) / 2.0,
        (x1 - x0) / 2.0,
        (y1 - y0) / 2.0,
    );
    for y in y0.floor() as i32..y1.ceil() as i32 {
        for x in x0.floor() as i32..x1.ceil() as i32 {
            let (fx, fy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let radius = match (fx < 0.0, fy < 0.0) {
                (true, true) => radii[0],
                (false, true) => radii[1],
                (false, false) => radii[2],
                (true, false) => radii[3],
            };
            let ax = fx.abs() - (hw - radius);
            let ay = fy.abs() - (hh - radius);
            let sdf = ax.max(0.0).hypot(ay.max(0.0)) + ax.max(ay).min(0.0) - radius;
            if sdf > 0.0 {
                continue;
            }
            if sdf > -border {
                cv.blend(x, y, edge, 1.0);
            } else if let Some(c) = fill {
                cv.blend(x, y, c, 1.0);
            }
        }
    }
}

/// A capsule bar: a dark rounded frame with `label` on its left cap and a thin track filled to
/// `share`, the fill's top row lighter for shine.
#[allow(clippy::too_many_arguments)]
fn capsule(
    cv: &mut Canvas,
    font: &Font,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    label: &str,
    share: f32,
    color: [u8; 3],
    s: f32,
) {
    let h = y1 - y0;
    panel(cv, (x0, y0, x1, y1), h / 2.0, 0.0, Some(FRAME), FRAME);
    let label_w = text_width(font, SMALL * s, label);
    draw_text(
        cv,
        font,
        SMALL * s,
        x0 + h / 2.0,
        y1 - (h - SMALL * s) / 2.0,
        label,
        LABEL_TEXT,
    );
    let inset = 3.0 * s;
    let (tx0, tx1) = (
        (x0 + h / 2.0 + label_w + 3.0 * s) as i32,
        (x1 - h / 2.0) as i32,
    );
    let (ty0, ty1) = ((y0 + inset) as i32, (y1 - inset) as i32);
    let split = tx0 + ((tx1 - tx0) as f32 * share.clamp(0.0, 1.0)).round() as i32;
    let shine = color.map(|c| c + (255 - c) / 2);
    for y in ty0..ty1 {
        for x in tx0..tx1 {
            let c = if x >= split {
                BAR_TRACK
            } else if y < ty0 + (2.0 * s) as i32 {
                shine
            } else {
                color
            };
            cv.blend(x, y, c, 1.0);
        }
    }
}

/// A game-style panel: hard shadow, dark frame, colored inner rim, light card. `corners` are
/// the outer radii (top left, top right, bottom right, bottom left) in layout pixels.
fn card(cv: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), s: f32, corners: [f32; 4]) {
    let d = 5.0 * s;
    let outer = corners.map(|r| r * s);
    let shadow = (x0 + d, y0 + d, x1 + d, y1 + d);
    panel_corners(cv, shadow, outer, 0.0, Some(SHADOW), SHADOW);
    panel_corners(cv, (x0, y0, x1, y1), outer, 4.0 * s, Some(CARD), FRAME);
    let r = 4.0 * s;
    let inner = outer.map(|o| (o - r).max(0.0));
    panel_corners(
        cv,
        (x0 + r, y0 + r, x1 - r, y1 - r),
        inner,
        2.0 * s,
        None,
        RIM,
    );
}

/// A small dark tag with bright text, like a stat label.
fn tag(cv: &mut Canvas, font: &Font, size: f32, x: f32, baseline: f32, text: &str) -> f32 {
    // The glyphs fill the full em above the baseline, so the pill pads around all of it.
    let pad = (size * 0.375).round();
    let w = text_width(font, size, text) + pad * 2.0;
    let (y0, y1) = (baseline - size - pad, baseline + pad);
    panel(
        cv,
        (x, y0, x + w, y1),
        (y1 - y0) / 2.0,
        0.0,
        Some(FRAME),
        FRAME,
    );
    draw_text(cv, font, size, x + pad, baseline, text, LABEL_TEXT);
    w
}

/// A right-pointing triangle cursor with its tip at `(x, y)`.
fn cursor(cv: &mut Canvas, x: f32, y: f32, size: f32) {
    for py in (y - size) as i32..=(y + size) as i32 {
        for px in (x - size * 1.2) as i32..x as i32 {
            let back = x - (px as f32 + 0.5);
            if (py as f32 + 0.5 - y).abs() <= back / 1.2 {
                cv.blend(px, py, FRAME, 1.0);
            }
        }
    }
}

/// `text`, shortened with an ellipsis to fit `max_width`.
fn fit(font: &Font, size: f32, text: &str, max_width: f32) -> String {
    if text_width(font, size, text) <= max_width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let short: String = chars.iter().chain(['…'].iter()).collect();
        if text_width(font, size, &short) <= max_width {
            return short;
        }
    }
    String::new()
}

/// Draw `text` with no smoothing: each glyph pixel is on or off.
fn draw_text(
    cv: &mut Canvas,
    font: &Font,
    size: f32,
    x: f32,
    baseline: f32,
    text: &str,
    color: [u8; 3],
) {
    let mut pen = x.round();
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, size);
        let left = pen as i32 + m.xmin;
        let top = baseline.round() as i32 - m.ymin - m.height as i32;
        for (i, &cov) in bitmap.iter().enumerate() {
            if cov >= 128 {
                let (gx, gy) = ((i % m.width.max(1)) as i32, (i / m.width.max(1)) as i32);
                cv.blend(left + gx, top + gy, color, 1.0);
            }
        }
        pen += m.advance_width.round();
    }
}

fn right(cv: &mut Canvas, font: &Font, size: f32, x: f32, y: f32, text: &str, color: [u8; 3]) {
    draw_text(
        cv,
        font,
        size,
        x - text_width(font, size, text),
        y,
        text,
        color,
    );
}

fn draw_overlay(
    font: &Font,
    snapshot: &AccountSnapshot,
    name: &str,
    selected: usize,
    w: u32,
    h: u32,
) -> Vec<[u8; 4]> {
    let mut cv = Canvas {
        w,
        h,
        px: vec![[0; 4]; (w * h) as usize],
    };
    // Laid out for a 600 x 600 frame, scaled to the real one.
    let s = w as f32 / 600.0;
    let at = |x0: f32, y0: f32, x1: f32, y1: f32| (x0 * s, y0 * s, x1 * s, y1 * s);
    let effective = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let (level, exp) = level_progress(effective);

    // Status panel: name and level, HP as days with contributions, EXP toward the next level.
    card(
        &mut cv,
        at(328.0, 376.0, 588.0, 470.0),
        s,
        [19.0, 0.0, 19.0, 0.0],
    );
    let level = level.to_string();
    let lv_w = text_width(font, BIG * s, &level);
    // The name gets whatever the level and its "LV" label leave, with a small gap.
    let name_room = 568.0 * s - lv_w - text_width(font, SMALL * s, "LV") - 8.0 * s - 346.0 * s;
    let name = fit(font, BIG * s, &name.to_uppercase(), name_room);
    draw_text(&mut cv, font, BIG * s, 346.0 * s, 406.0 * s, &name, INK);
    right(&mut cv, font, BIG * s, 570.0 * s, 406.0 * s, &level, INK);
    right(
        &mut cv,
        font,
        SMALL * s,
        568.0 * s - lv_w,
        406.0 * s,
        "LV",
        INK_SOFT,
    );
    let hp = snapshot.active_days as f32 / snapshot.window_days.max(1) as f32;
    let hp_color = if hp > 0.5 {
        HP_HIGH
    } else if hp > 0.2 {
        HP_MID
    } else {
        HP_LOW
    };
    // HP spans three quarters of the card, right-aligned, with its numbers under it; EXP spans the card,
    // sitting on its bottom edge.
    capsule(
        &mut cv,
        font,
        at(375.0, 414.0, 570.0, 428.0),
        "HP",
        hp,
        hp_color,
        s,
    );
    let days = format!("{}/{}", snapshot.active_days, snapshot.window_days);
    right(&mut cv, font, BIG * s, 570.0 * s, 450.0 * s, &days, INK);
    capsule(
        &mut cv,
        font,
        at(336.0, 462.0, 580.0, 476.0),
        "EXP",
        exp,
        EXP,
        s,
    );

    // Move panel: the repos, two by two, with the cursor on the selected one.
    card(&mut cv, at(8.0, 482.0, 432.0, 588.0), s, [10.0; 4]);
    for i in 0..4 {
        let (x, y) = (
            (42.0 + 200.0 * (i % 2) as f32) * s,
            (528.0 + 40.0 * (i / 2) as f32) * s,
        );
        let label = snapshot.top_repos.get(i).map_or("-".to_owned(), |r| {
            fit(font, BIG * s, &r.name.to_uppercase(), 170.0 * s)
        });
        draw_text(&mut cv, font, BIG * s, x, y, &label, INK);
        if i == selected {
            cursor(&mut cv, x - 8.0 * s, y - 8.0 * s, 7.0 * s);
        }
    }

    // The selected repo's commit count and language.
    card(&mut cv, at(444.0, 482.0, 588.0, 588.0), s, [10.0; 4]);
    tag(&mut cv, font, SMALL * s, 462.0 * s, 512.0 * s, "COMMITS");
    let commits = snapshot
        .top_repos
        .get(selected)
        .map_or("-".to_owned(), |r| r.total_commits.to_string());
    right(&mut cv, font, BIG * s, 570.0 * s, 544.0 * s, &commits, INK);
    let (lang, color) = snapshot
        .top_repos
        .get(selected)
        .filter(|r| !r.language.is_empty())
        .map_or(("-".to_owned(), INK_SOFT), |r| {
            (
                r.language.to_uppercase(),
                parse_hex_color(&r.hex_color).unwrap_or(INK),
            )
        });
    let chip = 10.0 * s;
    panel(
        &mut cv,
        (462.0 * s, 562.0 * s, 462.0 * s + chip, 562.0 * s + chip),
        1.0 * s,
        2.0 * s,
        Some(color),
        FRAME,
    );
    let lang = fit(font, SMALL * s, &lang, 96.0 * s);
    draw_text(&mut cv, font, SMALL * s, 478.0 * s, 571.0 * s, &lang, INK);

    cv.px
}

#[cfg(test)]
mod tests {
    use super::level_progress;

    #[test]
    fn levels_follow_the_cube_curve() {
        assert_eq!(level_progress(0), (1, 0.0));
        assert_eq!(level_progress(1), (2, 0.0));
        assert_eq!(level_progress(2), (2, 0.5));
        assert_eq!(level_progress(1000).0, 20);
        assert_eq!(level_progress(9000).0, 41);
        assert_eq!(level_progress(125_000), (100, 1.0));
        assert_eq!(level_progress(u64::MAX >> 4), (100, 1.0));
    }
}
