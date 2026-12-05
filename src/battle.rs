//! A battle-menu overlay over the bottom of the top-view whale, so the whale swims behind it:
//! a status panel (name, level as the whale's stage, HP as days with contributions, EXP toward
//! the next stage) and a move panel listing the repos committed to most. The cursor steps
//! through the moves; beside them are the selected repo's language and a PP count of public
//! repos out of all repos.

use fontdue::{Font, FontSettings};

use crate::coat::parse_hex_color;
use crate::history::AccountSnapshot;
use crate::hud::{draw_text, text_width, Canvas, FONT_BYTES};

/// Panels: a light card with a dark frame, a colored inner rim and a hard drop shadow.
const CARD: [u8; 3] = [244, 240, 228];
const FRAME: [u8; 3] = [36, 41, 51];
const RIM: [u8; 3] = [158, 124, 255];
const SHADOW: [u8; 3] = [8, 10, 14];
const INK: [u8; 3] = [40, 44, 52];
const INK_SOFT: [u8; 3] = [112, 116, 128];
const BAR_FRAME: [u8; 3] = [36, 41, 51];
const BAR_TRACK: [u8; 3] = [196, 190, 176];
const HP_HIGH: [u8; 3] = [56, 190, 86];
const HP_MID: [u8; 3] = [232, 176, 32];
const HP_LOW: [u8; 3] = [232, 72, 64];
const EXP: [u8; 3] = [64, 144, 240];
const LABEL_TEXT: [u8; 3] = [255, 214, 80];
/// Contribution counts where each whale stage starts (see `TulkunBiology::from_commits`).
const STAGE_FLOORS: [u64; 5] = [0, 150, 500, 1200, 2500];

/// One overlay per cursor position (one per move, at least one), each a full `w` x `h` RGBA
/// frame at export size whose transparent pixels let the whale show through.
pub fn render_battle_overlays(
    snapshot: &AccountSnapshot,
    name: &str,
    w: u32,
    h: u32,
) -> Vec<Vec<[u8; 4]>> {
    let font = Font::from_bytes(FONT_BYTES, FontSettings::default()).expect("bundled font parses");
    let positions = snapshot.top_repos.len().clamp(1, 4);
    (0..positions)
        .map(|selected| draw_overlay(&font, snapshot, name, selected, w, h))
        .collect()
}

/// The whale's stage (1 to 5) and how far it is toward the next one, from 0 to 1.
fn stage_progress(contributions: u64) -> (usize, f32) {
    let stage = STAGE_FLOORS.iter().filter(|&&f| contributions >= f).count();
    let progress = STAGE_FLOORS.get(stage).map_or(1.0, |&next| {
        let floor = STAGE_FLOORS[stage - 1];
        (contributions - floor) as f32 / (next - floor) as f32
    });
    (stage, progress)
}

/// Fill a rounded rectangle, with a `border`-wide edge in `edge` when given, or only the edge
/// when `fill` is `None`.
#[allow(clippy::too_many_arguments)]
fn panel(
    cv: &mut Canvas,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    radius: f32,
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
            let ax = (x as f32 + 0.5 - cx).abs() - (hw - radius);
            let ay = (y as f32 + 0.5 - cy).abs() - (hh - radius);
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

/// A framed bar filled to `share`, its top row lighter for a bit of shine.
fn bar(cv: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), share: f32, color: [u8; 3]) {
    let (x0, y0, x1, y1) = (x0 as i32, y0 as i32, x1 as i32, y1 as i32);
    let split = x0 + 2 + ((x1 - x0 - 4) as f32 * share.clamp(0.0, 1.0)).round() as i32;
    let shine = color.map(|c| c + (255 - c) / 2);
    for y in y0..y1 {
        for x in x0..x1 {
            let edge = y < y0 + 2 || y >= y1 - 2 || x < x0 + 2 || x >= x1 - 2;
            let c = if edge {
                BAR_FRAME
            } else if x >= split {
                BAR_TRACK
            } else if y < y0 + 4 {
                shine
            } else {
                color
            };
            cv.blend(x, y, c, 1.0);
        }
    }
}

/// A game-style panel: hard shadow, dark frame, colored inner rim, light card.
fn card(cv: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), s: f32) {
    let d = 5.0 * s;
    panel(
        cv,
        (x0 + d, y0 + d, x1 + d, y1 + d),
        10.0 * s,
        0.0,
        Some(SHADOW),
        SHADOW,
    );
    panel(cv, (x0, y0, x1, y1), 10.0 * s, 4.0 * s, Some(CARD), FRAME);
    let r = 4.0 * s;
    panel(
        cv,
        (x0 + r, y0 + r, x1 - r, y1 - r),
        7.0 * s,
        2.0 * s,
        None,
        RIM,
    );
}

/// A small dark tag with bright text, like a stat label.
fn tag(cv: &mut Canvas, font: &Font, size: f32, x: f32, baseline: f32, text: &str) -> f32 {
    let pad = size * 0.4;
    let w = text_width(font, size, text) + pad * 2.0;
    let (y0, y1) = (baseline - size * 0.95, baseline + size * 0.3);
    panel(cv, (x, y0, x + w, y1), size * 0.35, 0.0, Some(FRAME), FRAME);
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
    let (stage, exp) = stage_progress(effective);

    // Status panel: name and level, HP as days with contributions, EXP toward the next stage.
    card(&mut cv, at(282.0, 360.0, 588.0, 470.0), s);
    let name = fit(font, 19.0 * s, &name.to_uppercase(), 190.0 * s);
    draw_text(&mut cv, font, 19.0 * s, 300.0 * s, 392.0 * s, &name, INK);
    let lv_w = text_width(font, 19.0 * s, &stage.to_string());
    draw_text(
        &mut cv,
        font,
        19.0 * s,
        568.0 * s - lv_w,
        392.0 * s,
        &stage.to_string(),
        INK,
    );
    right(
        &mut cv,
        font,
        12.0 * s,
        566.0 * s - lv_w,
        392.0 * s,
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
    let tag_w = tag(&mut cv, font, 12.0 * s, 300.0 * s, 418.0 * s, "HP");
    bar(
        &mut cv,
        ((300.0 + 6.0) * s + tag_w, 405.0 * s, 570.0 * s, 421.0 * s),
        hp,
        hp_color,
    );
    let days = format!("{}/{}", snapshot.active_days, snapshot.window_days);
    right(&mut cv, font, 16.0 * s, 570.0 * s, 442.0 * s, &days, INK);
    let tag_w = tag(&mut cv, font, 10.0 * s, 300.0 * s, 456.0 * s, "EXP");
    bar(
        &mut cv,
        ((300.0 + 6.0) * s + tag_w, 447.0 * s, 570.0 * s, 457.0 * s),
        exp,
        EXP,
    );

    // Move panel: the repos, two by two, with the cursor on the selected one.
    card(&mut cv, at(8.0, 482.0, 432.0, 588.0), s);
    for i in 0..4 {
        let (x, y) = (
            (42.0 + 200.0 * (i % 2) as f32) * s,
            (524.0 + 40.0 * (i / 2) as f32) * s,
        );
        let label = snapshot.top_repos.get(i).map_or("-".to_owned(), |r| {
            fit(font, 18.0 * s, &r.name.to_uppercase(), 168.0 * s)
        });
        draw_text(&mut cv, font, 18.0 * s, x, y, &label, INK);
        if i == selected {
            cursor(&mut cv, x - 8.0 * s, y - 6.5 * s, 7.0 * s);
        }
    }

    // Repo count and the selected repo's language.
    card(&mut cv, at(444.0, 482.0, 588.0, 588.0), s);
    tag(&mut cv, font, 12.0 * s, 462.0 * s, 522.0 * s, "REPOS");
    let repos = format!("{}/{}", snapshot.public_repos, snapshot.total_repos);
    right(&mut cv, font, 18.0 * s, 570.0 * s, 522.0 * s, &repos, INK);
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
    let chip = 12.0 * s;
    panel(
        &mut cv,
        (462.0 * s, 552.0 * s, 462.0 * s + chip, 552.0 * s + chip),
        2.0 * s,
        2.0 * s,
        Some(color),
        FRAME,
    );
    let lang = fit(font, 15.0 * s, &lang, 96.0 * s);
    draw_text(&mut cv, font, 15.0 * s, 480.0 * s, 564.0 * s, &lang, INK);

    cv.px
}

#[cfg(test)]
mod tests {
    use super::stage_progress;

    #[test]
    fn stages_follow_the_whale() {
        assert_eq!(stage_progress(0), (1, 0.0));
        assert_eq!(stage_progress(500).0, 3);
        assert!((stage_progress(850).1 - 0.5).abs() < 1e-6);
        assert_eq!(stage_progress(9000), (5, 1.0));
    }
}
