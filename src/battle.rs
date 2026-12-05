//! A battle-menu overlay over the bottom of the top-view whale, so the whale swims behind it:
//! a status panel (name, level as the whale's stage, HP as days with contributions, EXP toward
//! the next stage) and a move panel listing the repos committed to most. The cursor steps
//! through the moves; beside them are the selected repo's language and a PP count of public
//! repos out of all repos.

use fontdue::{Font, FontSettings};

use crate::coat::parse_hex_color;
use crate::history::AccountSnapshot;
use crate::hud::{draw_text, text_width, Canvas, FONT_BYTES, MUTED, TEXT, TITLE, TRACK};

const PANEL: [u8; 3] = [22, 27, 34];
const BORDER: [u8; 3] = [201, 209, 217];
const HP_HIGH: [u8; 3] = [63, 185, 80];
const HP_MID: [u8; 3] = [210, 153, 34];
const HP_LOW: [u8; 3] = [248, 81, 73];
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

fn bar(cv: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), share: f32, color: [u8; 3]) {
    let split = x0 + (x1 - x0) * share.clamp(0.0, 1.0);
    for y in y0 as i32..y1 as i32 {
        for x in x0 as i32..x1 as i32 {
            let c = if (x as f32) < split { color } else { TRACK };
            cv.blend(x, y, c, 1.0);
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

    // Status panel.
    panel(
        &mut cv,
        at(290.0, 372.0, 590.0, 468.0),
        8.0 * s,
        3.0 * s,
        Some(PANEL),
        BORDER,
    );
    let name = fit(font, 18.0 * s, &name.to_uppercase(), 200.0 * s);
    draw_text(&mut cv, font, 18.0 * s, 306.0 * s, 398.0 * s, &name, TEXT);
    right(
        &mut cv,
        font,
        15.0 * s,
        574.0 * s,
        398.0 * s,
        &format!("Lv{stage}"),
        TEXT,
    );
    draw_text(&mut cv, font, 12.0 * s, 306.0 * s, 422.0 * s, "HP", TITLE);
    let hp = snapshot.active_days as f32 / snapshot.window_days.max(1) as f32;
    let hp_color = if hp > 0.5 {
        HP_HIGH
    } else if hp > 0.2 {
        HP_MID
    } else {
        HP_LOW
    };
    bar(&mut cv, at(334.0, 412.0, 574.0, 421.0), hp, hp_color);
    let days = format!("{}/{}", snapshot.active_days, snapshot.window_days);
    right(&mut cv, font, 14.0 * s, 574.0 * s, 442.0 * s, &days, TEXT);
    draw_text(&mut cv, font, 10.0 * s, 306.0 * s, 459.0 * s, "EXP", MUTED);
    bar(&mut cv, at(334.0, 453.0, 574.0, 458.0), exp, TITLE);

    // Move panel: the repos, two by two, with the cursor on the selected one.
    panel(
        &mut cv,
        at(10.0, 478.0, 440.0, 590.0),
        8.0 * s,
        3.0 * s,
        Some(PANEL),
        BORDER,
    );
    for i in 0..4 {
        let (x, y) = (
            (34.0 + 200.0 * (i % 2) as f32) * s,
            (522.0 + 44.0 * (i / 2) as f32) * s,
        );
        let label = snapshot
            .top_repos
            .get(i)
            .map_or("-".to_owned(), |r| fit(font, 17.0 * s, &r.name, 176.0 * s));
        draw_text(&mut cv, font, 17.0 * s, x, y, &label, TEXT);
        if i == selected {
            let box_ = (x - 12.0 * s, y - 24.0 * s, x + 186.0 * s, y + 11.0 * s);
            panel(&mut cv, box_, 6.0 * s, 2.0 * s, None, TITLE);
        }
    }

    // PP and the selected repo's language.
    panel(
        &mut cv,
        at(450.0, 478.0, 590.0, 590.0),
        8.0 * s,
        3.0 * s,
        Some(PANEL),
        BORDER,
    );
    draw_text(&mut cv, font, 14.0 * s, 466.0 * s, 522.0 * s, "PP", MUTED);
    let pp = format!("{}/{}", snapshot.public_repos, snapshot.total_repos);
    right(&mut cv, font, 17.0 * s, 574.0 * s, 522.0 * s, &pp, TEXT);
    let (lang, color) = snapshot
        .top_repos
        .get(selected)
        .filter(|r| !r.language.is_empty())
        .map_or(("-".to_owned(), MUTED), |r| {
            (
                r.language.clone(),
                parse_hex_color(&r.hex_color).unwrap_or(TEXT),
            )
        });
    let lang = fit(font, 15.0 * s, &lang, 108.0 * s);
    draw_text(&mut cv, font, 15.0 * s, 466.0 * s, 566.0 * s, &lang, color);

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
