//! Smooth-font stats strip drawn under the whale at export resolution, on a transparent
//! background: a "Languages by repo count"
//! block (title, share bar, legend for the top 3 languages) plus the stage and contribution count.

use fontdue::{Font, FontSettings};

use crate::coat::parse_hex_color;
use crate::history::AccountSnapshot;
use crate::render::TulkunBiology;

/// Inter (SIL Open Font License, see `assets/Inter-OFL.txt`).
static FONT_BYTES: &[u8] = include_bytes!("../assets/Inter.ttf");

/// Height of the strip in exported pixels.
pub const HUD_HEIGHT: u32 = 108;
/// Exported rows cut off the bottom of each frame: the band the whale is laid out to stay out of.
pub const HUD_CROP: u32 = 40;

const PAGE_BG: [u8; 3] = [13, 17, 23];
const TITLE: [u8; 3] = [158, 124, 255];
const TEXT: [u8; 3] = [201, 209, 217];
const MUTED: [u8; 3] = [139, 148, 158];
const TRACK: [u8; 3] = [48, 54, 61];
const FALLBACK_LANG: [u8; 3] = [110, 118, 129];

/// An RGBA strip; pixels with alpha 0 are transparent, every other pixel is fully opaque.
pub struct HudStrip {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[u8; 4]>,
}

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<[u8; 4]>,
}

impl Canvas {
    /// Blend `color` over the pixel with coverage `a` (0..=1). Coverage is snapped to eighths so
    /// antialiasing adds only a handful of colors to the 255-color GIF palette.
    fn blend(&mut self, x: i32, y: i32, color: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x as u32 >= self.w || y as u32 >= self.h {
            return;
        }
        let a = (a.clamp(0.0, 1.0) * 8.0).round() / 8.0;
        if a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y as u32 * self.w + x as u32) as usize];
        if p[3] == 0 {
            // shortcut: GIF has no partial transparency, so edges blend toward GitHub's dark page
            // color; on the light theme they show a faint dark fringe.
            *p = [PAGE_BG[0], PAGE_BG[1], PAGE_BG[2], 255];
        }
        for c in 0..3 {
            p[c] = (f32::from(p[c]) * (1.0 - a) + f32::from(color[c]) * a).round() as u8;
        }
    }
}

/// Fill the pixels from `(x0, y0)` up to (not including) `(x1, y1)`, colored by column.
fn fill_rect(cv: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, color: impl Fn(f32) -> [u8; 3]) {
    for y in y0.round() as i32..y1.round() as i32 {
        for x in x0.round() as i32..x1.round() as i32 {
            cv.blend(x, y, color(x as f32 + 0.5), 1.0);
        }
    }
}

fn text_width(font: &Font, size: f32, text: &str) -> f32 {
    text.chars()
        .map(|ch| font.metrics(ch, size).advance_width)
        .sum()
}

fn draw_text(
    cv: &mut Canvas,
    font: &Font,
    size: f32,
    x: f32,
    baseline: f32,
    text: &str,
    color: [u8; 3],
) {
    let mut pen = x;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, size);
        let left = pen.round() as i32 + m.xmin;
        let top = baseline.round() as i32 - m.ymin - m.height as i32;
        for (i, &cov) in bitmap.iter().enumerate() {
            let gx = (i % m.width.max(1)) as i32;
            let gy = (i / m.width.max(1)) as i32;
            cv.blend(left + gx, top + gy, color, f32::from(cov) / 255.0);
        }
        pen += m.advance_width;
    }
}

/// Render the stats strip for an export of `width` pixels.
pub fn render_hud(snapshot: &AccountSnapshot, width: u32) -> HudStrip {
    let font = Font::from_bytes(FONT_BYTES, FontSettings::default()).expect("bundled font parses");
    let h = HUD_HEIGHT;
    let mut cv = Canvas {
        w: width,
        h,
        px: vec![[0; 4]; (width * h) as usize],
    };

    let pad = 24.0;
    draw_text(
        &mut cv,
        &font,
        17.0,
        pad,
        30.0,
        "Languages by repo count",
        TITLE,
    );

    // Shares are out of every repository language, so the top 3 leave the rest of the bar as track.
    let total: u32 = snapshot.languages.iter().map(|l| l.repo_count).sum();
    let top: Vec<(&str, [u8; 3], f32)> = snapshot
        .languages
        .iter()
        .take(3)
        .map(|l| {
            let color = parse_hex_color(&l.hex_color).unwrap_or(FALLBACK_LANG);
            let pct = if total == 0 {
                0.0
            } else {
                l.repo_count as f32 * 100.0 / total as f32
            };
            (l.name.as_str(), color, pct)
        })
        .collect();

    let (bar_x0, bar_x1) = (pad, width as f32 - pad);
    let bar_w = bar_x1 - bar_x0;
    let mut stops = Vec::new();
    let mut acc = bar_x0;
    for &(_, color, pct) in &top {
        acc += bar_w * pct / 100.0;
        stops.push((acc, color));
    }
    fill_rect(&mut cv, bar_x0, 42.0, bar_x1, 50.0, |fx| {
        stops
            .iter()
            .find(|(end, _)| fx < *end)
            .map_or(TRACK, |&(_, c)| c)
    });

    // Legend: column-major like the reference card (1 and 2 on the left, 3 on the right).
    let legend_size = 13.0;
    let col_w = 176.0;
    for (i, &(name, color, pct)) in top.iter().enumerate() {
        let x = pad + (i / 2) as f32 * col_w;
        let baseline = 76.0 + (i % 2) as f32 * 22.0;
        fill_rect(&mut cv, x, baseline - 10.0, x + 10.0, baseline, |_| color);
        draw_text(
            &mut cv,
            &font,
            legend_size,
            x + 16.0,
            baseline,
            &format!("{name} {pct:.2}%"),
            TEXT,
        );
    }
    if top.is_empty() {
        draw_text(
            &mut cv,
            &font,
            legend_size,
            pad,
            76.0,
            "No public languages yet",
            MUTED,
        );
    }

    // Stage and contributions, right-aligned beside the legend.
    let effective = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let stage = title_case(TulkunBiology::from_commits(effective).hud_stage_label());
    let count = format!("{effective} contributions");
    for (text, baseline, color) in [(stage.as_str(), 76.0, TEXT), (count.as_str(), 98.0, MUTED)] {
        let x = width as f32 - pad - text_width(&font, legend_size, text);
        draw_text(&mut cv, &font, legend_size, x, baseline, text, color);
    }

    HudStrip {
        width,
        height: h,
        pixels: cv.px,
    }
}

/// `"STAGE 3: ADOLESCENT"` -> `"Stage 3: Adolescent"`.
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let lower = w.to_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::title_case;

    #[test]
    fn title_case_stage_labels() {
        assert_eq!(title_case("STAGE 3: ADOLESCENT"), "Stage 3: Adolescent");
        assert_eq!(title_case("STAGE 5: ADULT BULL"), "Stage 5: Adult Bull");
    }
}
