//! Full-body procedural pixel-art Tulkun renderer (Baby Calf -> Yearling -> Adolescent -> Adult Female -> Adult Male Bull)
//! with realistic deep-ocean cetacean swimming physics (slow, heavy, majestic), flapping pectoral scythe-wings,
//! trailing kuru neural whips, dual tail flukes, 4x4 ordered Bayer dithering, and bottom-left pixel-art HUD metrics.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::coat::{blend_ramps, ShadeRamp, TopCoat, TulkunCoat};
use crate::history::AccountSnapshot;
use crate::swim::{select_behavior, swim_at, Course};

/// Native canvas width in pixels (exported at 2x scale = 640px).
pub const FRAME_WIDTH_PIXELS: u32 = 320;
/// Native canvas height in pixels (exported at 2x scale = 280px).
pub const FRAME_HEIGHT_PIXELS: u32 = 140;
/// Native portrait canvas width for `CameraView::Breach` (exported at 2x scale = 480px).
pub const BREACH_WIDTH_PIXELS: u32 = 240;
/// Native portrait canvas height for `CameraView::Breach` (exported at 2x scale = 600px).
pub const BREACH_HEIGHT_PIXELS: u32 = 300;
/// Animation frame rate (25 FPS = exact 40ms / 4cs per GIF frame for smooth playback).
pub const FRAMES_PER_SECOND: u32 = 25;
/// Total frames in one seamless deep-ocean swimming loop (75 frames = 3.0 seconds at 25 FPS).
pub const LOOP_FRAME_COUNT: u32 = 75;
/// Native square pond for `CameraView::Top`, plus the 20 rows the stats strip trims off.
pub const TOP_POND_PIXELS: u32 = 280;
/// The top view's loop: three of the 75-frame body waves, nine seconds, room for a koi lap.
pub const TOP_LOOP_FRAME_COUNT: u32 = LOOP_FRAME_COUNT * 3;
/// Lap radius of the top-view pond, in native pixels.
const TOP_LAP_RADIUS: f64 = 82.0;
/// Canvas the top-view whale is drawn on before it is bent onto its lap; the fit leaves the
/// whale at most 150px long.
const TOP_SPRITE_SIZE: (u32, u32) = (178, 180);
/// The top-view body's length as a share of the other views', so its fins and tail look larger.
const TOP_BODY_SHARE: f64 = 0.8;
/// Deep water the top view tints toward with depth.
const DEEP_WATER: [u8; 3] = [8, 24, 48];

pub const OUTLINE_COLOR: [u8; 4] = [15, 18, 26, 255];

const BAYER_4X4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Camera perspective for rendering the Tulkun.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraView {
    /// Lateral side profile swim (shows calf-to-bull sensor crest, jaw triangles, and full fins).
    Side,
    /// Dynamic 3/4 dive perspective (Payakan reference pose with split head scoop).
    Dive,
    /// Dorsal top-down swim view.
    Top,
    /// Portrait breaching loop: Tulkun leaps from water, rotates/rolls over the apex, and dives back in.
    Breach,
}

impl CameraView {
    /// Native `(width, height)` pixel dimensions for this camera view.
    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            CameraView::Breach => (BREACH_WIDTH_PIXELS, BREACH_HEIGHT_PIXELS),
            CameraView::Top => (TOP_POND_PIXELS, TOP_POND_PIXELS + 20),
            CameraView::Side | CameraView::Dive => (FRAME_WIDTH_PIXELS, FRAME_HEIGHT_PIXELS),
        }
    }

    /// Frames in this view's seamless loop.
    pub fn loop_frame_count(&self) -> u32 {
        match self {
            CameraView::Top => TOP_LOOP_FRAME_COUNT,
            _ => LOOP_FRAME_COUNT,
        }
    }
}

/// A rendered RGBA pixel buffer of `width * height`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TulkunFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<[u8; 4]>,
}

impl TulkunFrame {
    pub fn as_rgba_bytes(&self) -> &[u8] {
        self.rgba_pixels.as_flattened()
    }
}

/// Biological growth parameters derived from commit/contribution count.
#[derive(Clone, Copy, Debug)]
pub struct TulkunBiology {
    pub commits: u64,
    pub growth: f64,
    pub maturity: f64,
    pub female_phase: f64,
    pub bull_phase: f64,
    pub body_len: f64,
    pub max_radius: f64,
    pub fin_stubbiness: f64,
    pub kuru_scale: f64,
    pub jaw_tooth_count: f64,
}

impl TulkunBiology {
    /// Compute Tulkun life-stage proportions on a log-like curve (`0` through `2,500+` contributions):
    /// - `0..150`: Stage 1: Baby Tulkun Calf
    /// - `150..500`: Stage 2: Yearling Calf
    /// - `500..1,200`: Stage 3: Adolescent Tulkun
    /// - `1,200..2,500`: Stage 4: Adult Female
    /// - `2,500+`: Stage 5: Adult Male Bull
    pub fn from_commits(commits: u64) -> Self {
        let g = ((commits as f64) / 2800.0).powf(0.45).clamp(0.0, 1.0);
        let maturity = smooth_step((g - 0.14) / 0.82);
        let female_phase = smooth_step((g - 0.42) / 0.34);
        let bull_phase = smooth_step((g - 0.72) / 0.25);

        let body_len = lerp(64.0, 186.0, g);
        let fatness_ratio = lerp(0.165, 0.115, maturity);
        let max_radius = body_len * fatness_ratio;

        Self {
            commits,
            growth: g,
            maturity,
            female_phase,
            bull_phase,
            body_len,
            max_radius,
            fin_stubbiness: lerp(0.52, 1.16, maturity),
            kuru_scale: smooth_step((g - 0.12) / 0.48),
            jaw_tooth_count: lerp(2.5, 6.0, maturity).round(),
        }
    }

    pub fn stage_name(&self) -> &'static str {
        if self.commits >= 2500 {
            "Adult Male Bull (Hooked Hammer-Crest)"
        } else if self.commits >= 1200 {
            "Mature Tulkun (Sloped Sensor Crest)"
        } else if self.commits >= 500 {
            "Adolescent Tulkun"
        } else if self.commits >= 150 {
            "Yearling Calf (Kuru Active)"
        } else {
            "Baby Tulkun Calf"
        }
    }

    pub fn hud_stage_label(&self) -> &'static str {
        if self.commits >= 2500 {
            "STAGE 5: ADULT BULL"
        } else if self.commits >= 1200 {
            "STAGE 4: MATURE TULKUN"
        } else if self.commits >= 500 {
            "STAGE 3: ADOLESCENT"
        } else if self.commits >= 150 {
            "STAGE 2: YEARLING CALF"
        } else {
            "STAGE 1: BABY CALF"
        }
    }
}

#[derive(Clone, Copy)]
struct SpineNode {
    x: f64,
    y: f64,
    r_top: f64,
    r_bot: f64,
    r: f64,
    u: f64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum PartKind {
    Opercular,
    MainWing,
    AuxFlipper,
    Kuru,
    Fluke,
    CrimsonScoop,
}

struct AppendagePart {
    z: i32,
    kind: PartKind,
    pts: Vec<SpineNode>,
}

struct SampleHit {
    u: f64,
    dist: f64,
    active_r: f64,
    lat_frac: f64,
    nx: f64,
    ny: f64,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn smooth_step(t: f64) -> f64 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

fn dither_threshold(px: u32, py: u32) -> f64 {
    (f64::from(BAYER_4X4[(py & 3) as usize][(px & 3) as usize]) + 0.5) / 16.0
}

fn choose_shade(ramp: &ShadeRamp, brightness: f64, px: u32, py: u32) -> [u8; 4] {
    let pos = brightness.clamp(0.0, 1.0) * (ramp.len() - 1) as f64;
    let base_idx = pos.floor() as usize;
    let shade_idx = base_idx + usize::from(pos.fract() > dither_threshold(px, py));
    ramp[shade_idx.min(ramp.len() - 1)]
}

fn hash_2d(ix: i64, iy: i64, seed: u64) -> f64 {
    let mut n = (ix as u64)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u64).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_442_695_041));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xFFFF_FFFF) as f64 / 4_294_967_295.0
}

fn smooth_noise(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash_2d(ix, iy, seed);
    let b = hash_2d(ix + 1, iy, seed);
    let c = hash_2d(ix, iy + 1, seed);
    let d = hash_2d(ix + 1, iy + 1, seed);
    a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy
}

fn sample_chain(pts: &[SpineNode], sx: f64, sy: f64) -> Option<SampleHit> {
    let mut best_norm = f64::INFINITY;
    let mut best = None;
    for seg in pts.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let vx = b.x - a.x;
        let vy = b.y - a.y;
        let l_sq = vx * vx + vy * vy;
        if l_sq < 1e-6 {
            continue;
        }
        let ox = sx - a.x;
        let oy = sy - a.y;
        let t = ((ox * vx + oy * vy) / l_sq).clamp(0.0, 1.0);
        let cx = a.x + t * vx;
        let cy = a.y + t * vy;
        let dist = (sx - cx).hypot(sy - cy);
        let r_top = a.r_top + t * (b.r_top - a.r_top);
        let r_bot = a.r_bot + t * (b.r_bot - a.r_bot);
        let len = l_sq.sqrt();
        let signed_lat = (ox * vy - oy * vx) / len;
        let active_r = if signed_lat < 0.0 { r_top } else { r_bot };
        let norm = dist / active_r;

        if dist <= active_r && norm < best_norm {
            best_norm = norm;
            best = Some(SampleHit {
                u: a.u + t * (b.u - a.u),
                dist,
                active_r,
                lat_frac: signed_lat / active_r,
                nx: (sx - cx) / active_r,
                ny: (sy - cy) / active_r,
            });
        }
    }
    best
}

fn pt_node(x: f64, y: f64, r: f64, u: f64) -> SpineNode {
    SpineNode {
        x,
        y,
        r_top: r,
        r_bot: r,
        r,
        u,
    }
}

/// Render a single still frame of the Tulkun.
pub fn render_still_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    view: CameraView,
) -> TulkunFrame {
    render_swim_frame(snapshot, coat, view, 12)
}

/// Render frame `frame_index` (`0..LOOP_FRAME_COUNT`) of the Tulkun's seamless deep-ocean swimming loop.
pub fn render_swim_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    view: CameraView,
    frame_index: u32,
) -> TulkunFrame {
    match view {
        CameraView::Breach => return render_breach_frame(snapshot, coat, frame_index),
        CameraView::Top => return render_top_frame(snapshot, coat, frame_index),
        CameraView::Dive => return render_dive_frame(snapshot, coat, frame_index),
        CameraView::Side => {}
    }

    let (w, h) = view.dimensions();
    let mut rgba_pixels = vec![[0_u8; 4]; (w * h) as usize];

    let effective_commits = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let bio = TulkunBiology::from_commits(effective_commits);

    // Seamless slow 5-second period phase in [0, TAU)
    let loop_turn = TAU * f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT);

    let body_len = bio.body_len;
    let _max_radius = bio.max_radius;
    let n_pts = (body_len.round() as usize).max(36);

    // Compute fixed reference bounding box at rest (loop_turn = 0) so the camera NEVER jitters or bounces!
    let (rest_spine, rest_parts) = build_pose_geometry(&bio, view, 0.0, w, h);
    let mut ref_min_x = f64::INFINITY;
    let mut ref_min_y = f64::INFINITY;
    let mut ref_max_x = f64::NEG_INFINITY;
    let mut ref_max_y = f64::NEG_INFINITY;
    for step in 0..8 {
        let (s_spine, s_parts) = build_pose_geometry(&bio, view, TAU * (step as f64 / 8.0), w, h);
        for p in &s_spine {
            ref_min_x = ref_min_x.min(p.x - p.r - 4.0);
            ref_max_x = ref_max_x.max(p.x + p.r + 4.0);
            ref_min_y = ref_min_y.min(p.y - p.r_top - 4.0);
            ref_max_y = ref_max_y.max(p.y + p.r_bot + 4.0);
        }
        for part in &s_parts {
            for p in &part.pts {
                ref_min_x = ref_min_x.min(p.x - p.r - 4.0);
                ref_max_x = ref_max_x.max(p.x + p.r + 4.0);
                ref_min_y = ref_min_y.min(p.y - p.r - 4.0);
                ref_max_y = ref_max_y.max(p.y + p.r + 4.0);
            }
        }
    }

    for p in &rest_spine {
        ref_min_x = ref_min_x.min(p.x - p.r - 4.0);
        ref_max_x = ref_max_x.max(p.x + p.r + 4.0);
        ref_min_y = ref_min_y.min(p.y - p.r_top - 4.0);
        ref_max_y = ref_max_y.max(p.y + p.r_bot + 4.0);
    }
    for part in &rest_parts {
        for p in &part.pts {
            ref_min_x = ref_min_x.min(p.x - p.r - 4.0);
            ref_max_x = ref_max_x.max(p.x + p.r + 4.0);
            ref_min_y = ref_min_y.min(p.y - p.r - 4.0);
            ref_max_y = ref_max_y.max(p.y + p.r + 4.0);
        }
    }

    // Reserve bottom 24px for the bottom-left HUD metrics so the whale never overlaps the text
    let hud_reserved_bottom = 22.0;
    let avail_w = f64::from(w) - 16.0;
    let avail_h = f64::from(h) - hud_reserved_bottom - 10.0;
    let raw_w = (ref_max_x - ref_min_x).max(1.0);
    let raw_h = (ref_max_y - ref_min_y).max(1.0);
    let fit_scale = (avail_w / raw_w).min(avail_h / raw_h).min(1.0);
    let ref_cx = (ref_min_x + ref_max_x) * 0.5;
    let ref_cy = (ref_min_y + ref_max_y) * 0.5;

    // Subtle, majestic deep-ocean glide drift (only 6px horizontal, 1.5px vertical)
    let glide_x = loop_turn.sin() * 5.0;
    let glide_y = loop_turn.cos() * 2.5;
    let target_cx = f64::from(w) * 0.52 + glide_x;
    let target_cy = (f64::from(h) - hud_reserved_bottom) * 0.48 + glide_y;

    // Build animated pose for current frame
    let (mut spine, mut parts) = build_pose_geometry(&bio, view, loop_turn, w, h);

    for p in &mut spine {
        p.x = target_cx + (p.x - ref_cx) * fit_scale;
        p.y = target_cy + (p.y - ref_cy) * fit_scale;
        p.r_top *= fit_scale;
        p.r_bot *= fit_scale;
        p.r *= fit_scale;
    }
    for part in &mut parts {
        for p in &mut part.pts {
            p.x = target_cx + (p.x - ref_cx) * fit_scale;
            p.y = target_cy + (p.y - ref_cy) * fit_scale;
            p.r_top *= fit_scale;
            p.r_bot *= fit_scale;
            p.r *= fit_scale;
        }
    }

    let mut min_x = w as usize;
    let mut min_y = h as usize;
    let mut max_x = 0_usize;
    let mut max_y = 0_usize;
    for p in &spine {
        let mr = p.r_top.max(p.r_bot) + 3.0;
        min_x = min_x.min((p.x - mr).floor().max(1.0) as usize);
        min_y = min_y.min((p.y - mr).floor().max(1.0) as usize);
        max_x = max_x.max(((p.x + mr).ceil() as usize).min(w as usize - 2));
        max_y = max_y.max(((p.y + mr).ceil() as usize).min(h as usize - 2));
    }
    for part in &parts {
        for p in &part.pts {
            min_x = min_x.min((p.x - p.r - 3.0).floor().max(1.0) as usize);
            min_y = min_y.min((p.y - p.r - 3.0).floor().max(1.0) as usize);
            max_x = max_x.max(((p.x + p.r + 3.0).ceil() as usize).min(w as usize - 2));
            max_y = max_y.max(((p.y + p.r + 3.0).ceil() as usize).min(h as usize - 2));
        }
    }

    let side_blades = build_side_blades(&spine, &bio, loop_turn, fit_scale);
    for (_, blade) in &side_blades {
        for p in &blade.bbox_pts {
            min_x = min_x.min((p.x - 3.0).floor().max(1.0) as usize);
            min_y = min_y.min((p.y - 3.0).floor().max(1.0) as usize);
            max_x = max_x.max(((p.x + 3.0).ceil() as usize).min(w as usize - 2));
            max_y = max_y.max(((p.y + 3.0).ceil() as usize).min(h as usize - 2));
        }
    }

    let light = [-0.30, -0.62, 0.72];
    let is_calf = bio.maturity < 0.36;

    let shade_part = |part: &AppendagePart, s: &SampleHit, px: u32, py: u32| -> [u8; 4] {
        let is_rim = s.dist > s.active_r - 0.7 && s.active_r > 1.6;
        let ramp = match part.kind {
            PartKind::MainWing | PartKind::Opercular => {
                if s.u > 0.62 || s.lat_frac.abs() > 0.38 {
                    &coat.cream
                } else if bio.maturity < 0.4 {
                    &coat.belly
                } else {
                    &coat.armor
                }
            }
            PartKind::Fluke => {
                let fluke_darken = smooth_noise(s.u * 6.0, s.lat_frac * 4.0, 55);
                if fluke_darken < bio.maturity * 1.15 {
                    if bio.maturity < 0.45 {
                        &coat.belly
                    } else {
                        &coat.armor
                    }
                } else {
                    &coat.cream
                }
            }
            PartKind::CrimsonScoop => &coat.crest_core,
            PartKind::Kuru => &coat.belly,
            PartKind::AuxFlipper => {
                if bio.maturity < 0.35 {
                    &coat.belly
                } else {
                    &coat.armor
                }
            }
        };

        if is_rim {
            return ramp[0];
        }
        let nz = (1.0 - (s.nx * s.nx + s.ny * s.ny)).max(0.0).sqrt();
        let mut bright = 0.26 + 0.72 * (s.nx * light[0] + s.ny * light[1] + nz * light[2]).max(0.0);
        if part.kind == PartKind::CrimsonScoop && (s.u * 18.0).sin() > 0.2 {
            bright += 0.18;
        }
        choose_shade(ramp, bright, px, py)
    };

    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let sx = px as f64 + 0.5;
            let sy = py as f64 + 0.5;
            let p_idx = py * (w as usize) + px;

            let mut painted = false;
            for (kind, blade) in side_blades.iter().filter(|(_, b)| b.z > 0) {
                if let Some(bh) = sample_curved_blade(blade, sx, sy) {
                    rgba_pixels[p_idx] =
                        shade_side_blade(*kind, &bh, is_calf, coat, px as u32, py as u32);
                    painted = true;
                    break;
                }
            }
            if !painted {
                for part in parts.iter().filter(|p| p.z > 0) {
                    if let Some(s) = sample_chain(&part.pts, sx, sy) {
                        rgba_pixels[p_idx] = shade_part(part, &s, px as u32, py as u32);
                        painted = true;
                        break;
                    }
                }
            }
            if painted {
                continue;
            }

            if let Some(b) = sample_chain(&spine, sx, sy) {
                if view != CameraView::Top
                    && bio.bull_phase > 0.35
                    && b.u > 0.08
                    && b.u < 0.18
                    && b.ny < -0.55
                    && (b.u - 0.08) / 0.10 < 0.65 * bio.bull_phase
                {
                    continue;
                }

                let mut ramp = if is_calf { &coat.belly } else { &coat.armor };
                let mut br = 0.26 + 0.52 * (-b.ny * 0.5 + 0.5).clamp(0.0, 1.0);

                if view == CameraView::Top {
                    let band_noise = (b.u * 38.0 + b.lat_frac.abs() * 5.5).sin();
                    if b.u < 0.18 && b.lat_frac.abs() < 0.62 && bio.female_phase > 0.25 {
                        ramp = &coat.crest_core;
                    } else if band_noise > (bio.maturity * 1.35 - 0.25) {
                        ramp = &coat.cream;
                    }
                    if b.dist > b.active_r - 0.8 {
                        rgba_pixels[p_idx] = ramp[0];
                        continue;
                    }
                } else {
                    if is_calf {
                        let p = smooth_noise(b.u * 9.5, b.ny * 4.2, 42);
                        if b.ny > 0.16
                            || (b.u > 0.03
                                && (p > 0.51 || (b.u * 19.0 - b.ny * 3.5 + p * 2.2).sin() > 0.68))
                        {
                            ramp = &coat.cream;
                            br = 0.52 + 0.40 * (1.0 - b.ny.abs());
                        }
                    } else {
                        let is_ventral = b.ny > 0.14;
                        if is_ventral {
                            if b.u < 0.34 && (b.ny > 0.32 || b.u < 0.20) {
                                ramp = &coat.cream;
                                br = 0.58 + 0.28 * (1.0 - b.ny * 0.5);
                            } else {
                                ramp = &coat.belly;
                                br = 0.42 + 0.32 * (1.0 - b.ny * 0.4);
                            }
                        }
                        if b.u < 0.18 && b.ny < -0.38 {
                            ramp = if bio.female_phase > 0.3 && bio.bull_phase < 0.4 && b.u < 0.04 {
                                &coat.crest_tip
                            } else {
                                &coat.crest_core
                            };
                        }
                        if b.u > 0.03 && b.u < 0.22 && b.ny > -0.15 && b.ny < 0.68 {
                            let tooth = ((b.u - 0.03) * bio.jaw_tooth_count * 32.0).sin();
                            ramp = if b.ny > 0.15 + tooth.max(0.0) * 0.32 {
                                &coat.cream
                            } else {
                                &coat.armor
                            };
                        }
                        if !is_ventral
                            && b.u > 0.22
                            && ((b.u * 24.0 - b.ny * 4.2).sin()
                                + 0.45 * (b.u * 14.0 + b.ny * 5.0).cos())
                            .abs()
                                < 0.16
                        {
                            ramp = if b.u < 0.42 { &coat.cream } else { &coat.belly };
                            br = 0.56;
                        }
                    }

                    if (b.u - 0.185).abs() * body_len * fit_scale < 2.2
                        && (b.ny - 0.02).abs() * b.active_r < 2.2
                    {
                        rgba_pixels[p_idx] = [240, 175, 95, 255];
                        continue;
                    }

                    if b.dist > b.active_r - 1.0 && b.active_r > 2.2 {
                        br *= 0.66;
                    }
                }

                rgba_pixels[p_idx] = choose_shade(ramp, br, px as u32, py as u32);
                continue;
            }

            let mut painted_bg = false;
            for (kind, blade) in side_blades.iter().filter(|(_, b)| b.z < 0) {
                if let Some(bh) = sample_curved_blade(blade, sx, sy) {
                    rgba_pixels[p_idx] =
                        shade_side_blade(*kind, &bh, is_calf, coat, px as u32, py as u32);
                    painted_bg = true;
                    break;
                }
            }
            if !painted_bg {
                for part in parts.iter().filter(|p| p.z < 0) {
                    if let Some(s) = sample_chain(&part.pts, sx, sy) {
                        rgba_pixels[p_idx] = shade_part(part, &s, px as u32, py as u32);
                        break;
                    }
                }
            }
        }
    }

    // 1px Dark Pixel-Art Outline Pass around the Tulkun
    let orig = rgba_pixels.clone();
    let stride = w as usize;
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            let idx = py * stride + px;
            if orig[idx][3] != 0 {
                continue;
            }
            if orig[idx - 1][3] != 0
                || orig[idx + 1][3] != 0
                || orig[idx - stride][3] != 0
                || orig[idx + stride][3] != 0
            {
                rgba_pixels[idx] = OUTLINE_COLOR;
            }
        }
    }

    // Paint subtle drifting deep-ocean bioluminescent plankton motes
    // Removed background dots around creature as requested

    let _ = n_pts;
    TulkunFrame {
        width: w,
        height: h,
        rgba_pixels,
    }
}

fn build_side_blades(
    spine: &[SpineNode],
    bio: &TulkunBiology,
    phase: f64,
    fit_scale: f64,
) -> Vec<(PartKind, CurvedBlade)> {
    let mr = bio.max_radius * fit_scale;
    let stub = ((bio.fin_stubbiness - 0.52) / 0.64).clamp(0.0, 1.0);
    let flap = (phase - 0.65).sin() * mr * 0.48;
    let aux_flap = (phase - 0.95).cos() * mr * 0.24;
    let fl_whip = (phase - 2.05).cos() * 0.14;
    let mut out = Vec::with_capacity(5);

    // 1. Foreground sweeping pectoral scythe-wing (matches Dive fin structure)
    let (mx, my, _, _, mrb, mtx, mty, mnx) = spine_frame_at(spine, 0.37);
    let (vnx, vny) = (mnx, mtx);
    let wl = mr * lerp(1.95, 3.65, stub);
    let near_wing = build_curved_blade(
        (mx + vnx * mrb * 0.22, my + vny * mrb * 0.22),
        (
            mx + mtx * wl * 0.22 + vnx * (wl * 0.32 + flap * 0.25),
            my + mty * wl * 0.22 + vny * (wl * 0.32 + flap * 0.25),
        ),
        (
            mx + mtx * wl * 0.64 + vnx * (wl * 0.64 + flap * 0.60),
            my + mty * wl * 0.64 + vny * (wl * 0.64 + flap * 0.60),
        ),
        (
            mx + mtx * wl * 1.02 + vnx * (wl * 0.82 + flap * 0.88),
            my + mty * wl * 1.02 + vny * (wl * 0.82 + flap * 0.88),
        ),
        |s| leaf_half_profile(s, mr * 0.26, mr * lerp(0.36, 0.50, stub), 0.34, 0.12),
        |s| leaf_half_profile(s, mr * 0.20, mr * lerp(0.28, 0.38, stub), 0.28, 0.10),
        4,
        0.5,
    );
    out.push((PartKind::MainWing, near_wing));

    // 2. Curved opercular fin
    let (ox, oy, _, _, orb, otx, oty, onx) = spine_frame_at(spine, 0.24);
    let (ovx, ovy) = (onx, otx);
    let op_len = mr * lerp(0.95, 1.48, stub);
    let op_fin = build_curved_blade(
        (ox + ovx * orb * 0.32, oy + ovy * orb * 0.32),
        (
            ox + otx * op_len * 0.25 + ovx * (orb * 0.35 + op_len * 0.45 + aux_flap * 0.3),
            oy + oty * op_len * 0.25 + ovy * (orb * 0.35 + op_len * 0.45 + aux_flap * 0.3),
        ),
        (
            ox + otx * op_len * 0.58 + ovx * (orb * 0.30 + op_len * 0.80 + aux_flap * 0.7),
            oy + oty * op_len * 0.58 + ovy * (orb * 0.30 + op_len * 0.80 + aux_flap * 0.7),
        ),
        (
            ox + otx * op_len * 0.84 + ovx * (orb * 0.20 + op_len * 0.96 + aux_flap),
            oy + oty * op_len * 0.84 + ovy * (orb * 0.20 + op_len * 0.96 + aux_flap),
        ),
        |s| leaf_half_profile(s, mr * 0.16, mr * 0.26, 0.42, 0.14),
        |s| leaf_half_profile(s, mr * 0.12, mr * 0.20, 0.38, 0.12),
        3,
        0.3,
    );
    out.push((PartKind::Opercular, op_fin));

    // 3. Foreshortened far-side pectoral wing behind the torso (matches Dive dorsal far wing)
    if bio.maturity > 0.20 {
        let (fx, fy, _, frt, _, ftx, fty, fnx) = spine_frame_at(spine, 0.33);
        let (fvx, fvy) = (-fnx, -ftx);
        let fwl = wl * 0.62;
        let far_wing = build_curved_blade(
            (fx + fvx * frt * 0.30, fy + fvy * frt * 0.30),
            (
                fx + ftx * fwl * 0.24 + fvx * (fwl * 0.36 - flap * 0.2),
                fy + fty * fwl * 0.24 + fvy * (fwl * 0.36 - flap * 0.2),
            ),
            (
                fx + ftx * fwl * 0.65 + fvx * (fwl * 0.56 - flap * 0.4),
                fy + fty * fwl * 0.65 + fvy * (fwl * 0.56 - flap * 0.4),
            ),
            (
                fx + ftx * fwl * 0.98 + fvx * (fwl * 0.62 - flap * 0.5),
                fy + fty * fwl * 0.98 + fvy * (fwl * 0.62 - flap * 0.5),
            ),
            |s| leaf_half_profile(s, mr * 0.18, mr * 0.32, 0.36, 0.12),
            |s| leaf_half_profile(s, mr * 0.16, mr * 0.26, 0.32, 0.10),
            -2,
            0.4,
        );
        out.push((PartKind::AuxFlipper, far_wing));
    }

    // 4. Broad curved caudal tail flukes trailing behind the peduncle
    let (tx, ty, _, _, _, t_dir_x, t_dir_y, _) = spine_frame_at(spine, 0.95);
    let base_ang = t_dir_y.atan2(t_dir_x);
    for (idx, (a_off, curve, len_f, z)) in [
        (-0.48 + fl_whip, -0.20, 2.30, -1),
        (0.28 + fl_whip, 0.24, 2.45, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let a1 = base_ang + a_off;
        let a2 = a1 + curve;
        let flen = mr * lerp(1.65, 2.55, stub) * (len_f / 2.4);
        let d1 = (a1.cos(), a1.sin());
        let dm = (((a1 + a2) * 0.5).cos(), ((a1 + a2) * 0.5).sin());
        let d2 = (a2.cos(), a2.sin());
        let blade = build_curved_blade(
            (tx, ty),
            (tx + d1.0 * flen * 0.34, ty + d1.1 * flen * 0.34),
            (tx + dm.0 * flen * 0.70, ty + dm.1 * flen * 0.70),
            (tx + d2.0 * flen, ty + d2.1 * flen),
            |s| {
                leaf_half_profile(s, mr * 0.11, mr * lerp(0.24, 0.34, stub), 0.56, 0.24)
                    .max(if s < 0.92 { 0.65 } else { 0.40 })
            },
            |s| {
                leaf_half_profile(s, mr * 0.09, mr * lerp(0.20, 0.28, stub), 0.54, 0.24)
                    .max(if s < 0.92 { 0.62 } else { 0.40 })
            },
            z,
            idx as f64,
        );
        out.push((PartKind::Fluke, blade));
    }

    out
}

fn shade_side_blade(
    kind: PartKind,
    hit: &BladeHit,
    is_calf: bool,
    coat: &TulkunCoat,
    px: u32,
    py: u32,
) -> [u8; 4] {
    match kind {
        PartKind::MainWing => {
            let is_trim = hit.norm_lat > 0.22 || hit.norm_lat < -0.58 || hit.s > 0.72;
            let ramp = if is_trim {
                &coat.cream
            } else if is_calf {
                &coat.belly
            } else {
                &coat.armor
            };
            let mut br = if is_trim {
                0.62 + 0.32 * (1.0 - hit.norm_lat.abs())
            } else {
                0.22 + 0.36 * (1.0 - hit.norm_lat.abs())
            };
            if hit.edge_dist < 0.85 && !is_trim {
                br *= 0.72;
            }
            choose_shade(ramp, br, px, py)
        }
        PartKind::Opercular => {
            let is_trim = hit.s > 0.52 || hit.norm_lat > 0.30;
            let ramp = if is_trim {
                &coat.cream
            } else if is_calf {
                &coat.belly
            } else {
                &coat.armor
            };
            let br = if is_trim {
                0.62 + 0.30 * hit.s
            } else {
                0.26 + 0.32 * (1.0 - hit.norm_lat.abs())
            };
            choose_shade(ramp, br, px, py)
        }
        PartKind::AuxFlipper => {
            let ramp = if is_calf { &coat.belly } else { &coat.armor };
            choose_shade(ramp, 0.18 + 0.18 * (1.0 - hit.norm_lat.abs()), px, py)
        }
        PartKind::Fluke => {
            let ramp = if is_calf {
                if hit.s < 0.25 && hit.norm_lat.abs() < 0.30 {
                    &coat.belly
                } else {
                    &coat.cream
                }
            } else if hit.s > 0.70 && hit.edge_dist < 1.3 {
                &coat.cream
            } else {
                &coat.armor
            };
            let br = if is_calf {
                0.58 + 0.32 * (1.0 - hit.norm_lat.abs())
            } else {
                0.22 + 0.32 * (1.0 - hit.norm_lat.abs())
            };
            choose_shade(ramp, br, px, py)
        }
        PartKind::CrimsonScoop => {
            if hit.norm_lat < -0.44 {
                choose_shade(&coat.cream, 0.64 + 0.28 * (1.0 - hit.s * 0.4), px, py)
            } else if hit.norm_lat > 0.50 {
                choose_shade(&coat.armor, 0.20, px, py)
            } else {
                choose_shade(
                    &coat.crest_core,
                    0.24 + 0.40 * (1.0 - hit.norm_lat.abs()),
                    px,
                    py,
                )
            }
        }
        PartKind::Kuru => choose_shade(&coat.belly, 0.52, px, py),
    }
}

/// Build the spine and appendages for a given `loop_turn` phase (`0..TAU`) with realistic, gentle deep-sea motion.
fn build_pose_geometry(
    bio: &TulkunBiology,
    view: CameraView,
    loop_turn: f64,
    w: u32,
    h: u32,
) -> (Vec<SpineNode>, Vec<AppendagePart>) {
    let body_len = bio.body_len;
    let max_radius = bio.max_radius;
    let n_pts = (body_len.round() as usize).max(36);
    let mut spine = Vec::with_capacity(n_pts);

    let dir = if view == CameraView::Dive { 1.0 } else { -1.0 };
    let start_x = f64::from(w) * 0.50 + dir * (body_len * 0.42);
    let center_y = f64::from(h) * 0.44;

    // Realistic, slow, heavy cetacean physics (single 1x harmonic per 75-frame cycle, ~75% lower amplitude!)
    let pitch_angle = loop_turn.cos() * 0.065;
    let wave_amp = max_radius * 0.62;

    for i in 0..n_pts {
        let u = i as f64 / (n_pts - 1) as f64;
        let x = start_x - dir * (u * body_len);

        // Heavy head stays steady; smooth single-harmonic traveling wave glides down the tail stock
        let head_bob = loop_turn.sin() * (max_radius * 0.14) * (1.0 - u).powf(1.3);
        let tail_stroke = (u * PI * 2.35 - loop_turn).sin() * wave_amp * u.powf(0.92);
        let pitch_offset = (u - 0.35) * body_len * pitch_angle.sin();

        let mut y = center_y + head_bob + tail_stroke + pitch_offset;
        if view == CameraView::Dive {
            let arch = -(u * PI * 0.92).sin() * (max_radius * 1.05)
                + if u < 0.45 {
                    ((0.45 - u) / 0.45).powf(1.4) * (max_radius * 0.70)
                } else {
                    0.0
                };
            y += arch;
        }

        let (mut r_top, r_bot) = if u < 0.24 {
            let hu = u / 0.24;
            let base_top = max_radius * lerp(0.38, 0.92, hu.powf(0.55));
            let calf_bump = (hu * PI).sin() * (max_radius * 0.16);
            let fem_wedge = (1.0 - hu).max(0.0).powf(1.2)
                * ((hu * 4.0).min(1.0) * FRAC_PI_2).sin()
                * (max_radius * 0.65);
            let bull_crest = if hu < 0.45 {
                ((hu / 0.45) * FRAC_PI_2).sin() * (max_radius * 1.35)
            } else {
                (((1.0 - hu) / 0.55).max(0.0)).powf(1.6) * (max_radius * 0.75)
            };
            let crest_add = if view == CameraView::Top {
                0.0
            } else {
                calf_bump * (1.0 - bio.female_phase)
                    + fem_wedge * bio.female_phase * (1.0 - bio.bull_phase * 0.4)
                    + bull_crest * bio.bull_phase
            };
            let bot = max_radius * lerp(0.32, 0.96, ((hu * 1.3).min(1.0) * FRAC_PI_2).sin());
            (base_top + crest_add, bot)
        } else if u < 0.68 {
            let mu = (u - 0.24) / 0.44;
            let env = (mu * PI * 0.48).cos();
            (max_radius * 0.95 * env, max_radius * 0.98 * env)
        } else {
            let tu = (u - 0.68) / 0.32;
            let taper = lerp(0.48, 0.13, tu.powf(0.85));
            (max_radius * taper, max_radius * taper)
        };

        r_top = r_top.max(1.2);
        let r_bot = r_bot.max(1.2);
        spine.push(SpineNode {
            x,
            y,
            r_top,
            r_bot,
            r: (r_top + r_bot) * 0.5,
            u,
        });
    }

    let get_pt = |u_val: f64| -> SpineNode {
        let idx = ((u_val * (spine.len() - 1) as f64).round() as usize).min(spine.len() - 1);
        spine[idx]
    };

    let mut parts = Vec::new();
    let fin_scale = bio.fin_stubbiness;
    // Slow, graceful deep-ocean fin sculling (1x loop_turn instead of 2x, gentle amplitude)
    let wing_flap = (loop_turn - 0.65).sin() * (max_radius * 0.78);
    let aux_flap = (loop_turn - 0.95).cos() * (max_radius * 0.42);
    let fluke_whip = (loop_turn - 2.05).cos() * (max_radius * 0.72);

    if view == CameraView::Top {
        for side in [-1.0, 1.0] {
            let op_root = get_pt(0.23);
            let op_len = max_radius * 1.35 * fin_scale;
            parts.push(AppendagePart {
                z: 2,
                kind: PartKind::Opercular,
                pts: vec![
                    pt_node(
                        op_root.x,
                        op_root.y + side * op_root.r * 0.75,
                        max_radius * 0.26,
                        0.0,
                    ),
                    pt_node(
                        op_root.x - dir * (op_len * 0.45 + aux_flap * 0.3),
                        op_root.y + side * (op_root.r * 0.75 + op_len * 0.85),
                        max_radius * 0.22,
                        0.5,
                    ),
                    pt_node(
                        op_root.x - dir * (op_len * 0.75 + aux_flap * 0.6),
                        op_root.y + side * (op_root.r * 0.75 + op_len * 1.15),
                        1.0,
                        1.0,
                    ),
                ],
            });

            let main_root = get_pt(0.38);
            let main_len = max_radius * 3.45 * fin_scale;
            parts.push(AppendagePart {
                z: 3,
                kind: PartKind::MainWing,
                pts: vec![
                    pt_node(
                        main_root.x,
                        main_root.y + side * main_root.r * 0.75,
                        max_radius * 0.42,
                        0.0,
                    ),
                    pt_node(
                        main_root.x - dir * (main_len * 0.28 + wing_flap * 0.3),
                        main_root.y + side * (main_root.r + main_len * 0.52),
                        max_radius * 0.36,
                        0.33,
                    ),
                    pt_node(
                        main_root.x - dir * (main_len * 0.68 + wing_flap * 0.7),
                        main_root.y + side * (main_root.r + main_len * 0.96),
                        max_radius * 0.22,
                        0.66,
                    ),
                    pt_node(
                        main_root.x - dir * (main_len * 0.98 + wing_flap * 1.1),
                        main_root.y + side * (main_root.r + main_len * 1.18),
                        1.0,
                        1.0,
                    ),
                ],
            });

            if bio.kuru_scale > 0.05 {
                let k_len = max_radius * 2.6 * bio.kuru_scale;
                parts.push(AppendagePart {
                    z: 1,
                    kind: PartKind::Kuru,
                    pts: vec![
                        pt_node(
                            op_root.x - dir * 4.0,
                            op_root.y + side * op_root.r * 0.9,
                            1.2,
                            0.0,
                        ),
                        pt_node(
                            op_root.x - dir * k_len * 0.6,
                            op_root.y + side * (op_root.r * 1.15 + k_len * 0.22 + aux_flap * 0.4),
                            0.95,
                            0.5,
                        ),
                        pt_node(
                            op_root.x - dir * k_len * 1.15,
                            op_root.y + side * (op_root.r * 1.05 + k_len * 0.15 - aux_flap * 0.5),
                            0.75,
                            1.0,
                        ),
                    ],
                });
            }

            let pelv_root = get_pt(0.82);
            let p_len = max_radius * 1.15 * fin_scale;
            parts.push(AppendagePart {
                z: 2,
                kind: PartKind::Fluke,
                pts: vec![
                    pt_node(
                        pelv_root.x,
                        pelv_root.y + side * pelv_root.r * 0.6,
                        max_radius * 0.22,
                        0.0,
                    ),
                    pt_node(
                        pelv_root.x - dir * p_len * 0.65,
                        pelv_root.y + side * (pelv_root.r + p_len * 0.75),
                        max_radius * 0.28,
                        0.5,
                    ),
                    pt_node(
                        pelv_root.x - dir * p_len * 1.0,
                        pelv_root.y + side * (pelv_root.r + p_len * 0.95),
                        1.1,
                        1.0,
                    ),
                ],
            });

            let c_root = get_pt(0.96);
            let c_len = max_radius * 2.15 * fin_scale;
            parts.push(AppendagePart {
                z: 2,
                kind: PartKind::Fluke,
                pts: vec![
                    pt_node(c_root.x, c_root.y + side * 1.5, max_radius * 0.26, 0.0),
                    pt_node(
                        c_root.x - dir * c_len * 0.55,
                        c_root.y + side * c_len * 0.48 + fluke_whip * 0.3,
                        max_radius * 0.34,
                        0.5,
                    ),
                    pt_node(
                        c_root.x - dir * c_len * 1.05,
                        c_root.y + side * c_len * 0.72 + fluke_whip * 0.6,
                        1.0,
                        1.0,
                    ),
                ],
            });
        }
    } else {
        if bio.kuru_scale > 0.05 {
            let op_root = get_pt(0.24);
            let k_end = get_pt(0.44);
            parts.push(AppendagePart {
                z: 2,
                kind: PartKind::Kuru,
                pts: vec![
                    pt_node(
                        op_root.x - dir * 3.0,
                        op_root.y + op_root.r_bot * 0.85,
                        1.2,
                        0.0,
                    ),
                    pt_node(
                        (op_root.x + k_end.x) * 0.5,
                        op_root.y + op_root.r_bot * 1.25 + 3.0 + aux_flap * 0.6,
                        1.0,
                        0.5,
                    ),
                    pt_node(k_end.x, k_end.y + k_end.r_bot * 0.75, 0.9, 1.0),
                ],
            });
        }

        let pelv_root = get_pt(0.82);
        let p_scale = max_radius * 1.10 * fin_scale;
        parts.push(AppendagePart {
            z: -1,
            kind: PartKind::AuxFlipper,
            pts: vec![
                pt_node(
                    pelv_root.x,
                    pelv_root.y + pelv_root.r_bot * 0.6,
                    p_scale * 0.24,
                    0.0,
                ),
                pt_node(
                    pelv_root.x - dir * p_scale * 0.55,
                    pelv_root.y + pelv_root.r_bot * 0.7 + p_scale * 0.45 + fluke_whip * 0.4,
                    p_scale * 0.32,
                    0.5,
                ),
                pt_node(
                    pelv_root.x - dir * p_scale * 0.85,
                    pelv_root.y + pelv_root.r_bot * 0.7 + p_scale * 0.62 + fluke_whip * 0.7,
                    1.1,
                    1.0,
                ),
            ],
        });

        if view == CameraView::Dive && bio.female_phase > 0.2 {
            let snout = get_pt(0.03);
            let s_len = max_radius * 1.65 * bio.female_phase;
            parts.push(AppendagePart {
                z: -2,
                kind: PartKind::CrimsonScoop,
                pts: vec![
                    pt_node(snout.x - 4.0, snout.y, max_radius * 0.50, 0.0),
                    pt_node(
                        snout.x + s_len * 0.55,
                        snout.y - s_len * 0.12,
                        max_radius * 0.62,
                        0.5,
                    ),
                    pt_node(
                        snout.x + s_len * 0.95,
                        snout.y - s_len * 0.22,
                        max_radius * 0.38,
                        1.0,
                    ),
                ],
            });
        }
    }

    (spine, parts)
}

/// Paint subtle, slowly drifting deep-ocean bioluminescent plankton motes around the whale.
#[allow(dead_code)]
fn paint_deep_ocean_motes(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    loop_turn: f64,
    coat: &TulkunCoat,
) {
    const MOTE_SEEDS: [(f64, f64, f64); 10] = [
        (38.0, 22.0, 0.0),
        (92.0, 18.0, 1.1),
        (164.0, 14.0, 2.3),
        (248.0, 24.0, 3.7),
        (292.0, 48.0, 0.8),
        (28.0, 78.0, 4.2),
        (134.0, 108.0, 5.1),
        (218.0, 114.0, 1.9),
        (278.0, 102.0, 2.8),
        (72.0, 96.0, 3.3),
    ];

    for (i, &(bx, by, phase_off)) in MOTE_SEEDS.iter().enumerate() {
        let mx = (bx + (loop_turn + phase_off).cos() * 4.0).round() as i32;
        let my = (by + (loop_turn + phase_off).sin() * 2.5).round() as i32;
        if mx <= 2 || mx >= w as i32 - 3 || my <= 2 || my >= h as i32 - 24 {
            continue;
        }
        let idx = (my as u32 * w + mx as u32) as usize;
        if rgba_pixels[idx][3] == 0 {
            let color = if i % 2 == 0 {
                coat.belly[3]
            } else {
                coat.cream[2]
            };
            rgba_pixels[idx] = color;
        }
    }
}

/// Native dimensions for the 1280x640 (4x scaled) shareable evolution & social preview card.
pub const SHARE_CARD_WIDTH_PIXELS: u32 = 320;
pub const SHARE_CARD_HEIGHT_PIXELS: u32 = 160;

/// Render a 320x160 native frame (exported at 4x = 1280x640) for social sharing ("Your Tulkun This Year" card & repo social preview).
pub fn render_share_card_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    view: CameraView,
) -> Vec<[u8; 4]> {
    let w = SHARE_CARD_WIDTH_PIXELS;
    let h = SHARE_CARD_HEIGHT_PIXELS;
    let bg = [13_u8, 17, 23, 255];
    let panel_bg = [19_u8, 25, 34, 255];
    let border_col = coat.belly[1];
    let mut pixels = vec![bg; (w * h) as usize];

    // Outer 1px border frame at 3px inset
    for x in 3..(w - 3) {
        pixels[(3 * w + x) as usize] = border_col;
        pixels[((h - 4) * w + x) as usize] = border_col;
    }
    for y in 3..(h - 3) {
        pixels[(y * w + 3) as usize] = border_col;
        pixels[(y * w + (w - 4)) as usize] = border_col;
    }

    // Top header banner bar (y = 4..18)
    for y in 4..18 {
        for x in 4..(w - 4) {
            pixels[(y * w + x) as usize] = panel_bg;
        }
    }
    for x in 4..(w - 4) {
        pixels[(18 * w + x) as usize] = border_col;
    }

    let effective_commits = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let bio = TulkunBiology::from_commits(effective_commits);

    draw_pixel_string(&mut pixels, w, h, 9, 9, "GIT-TULKUN", coat.cream[3]);
    let stage_short = bio.hud_stage_label();
    let right_x = w.saturating_sub((stage_short.len() as u32) * 4 + 8);
    draw_pixel_string(&mut pixels, w, h, right_x, 9, stage_short, coat.belly[3]);

    // Composite still Tulkun frame into center
    let still = render_still_frame(snapshot, coat, view);
    if still.width == FRAME_WIDTH_PIXELS && still.height == FRAME_HEIGHT_PIXELS {
        for sy in 0..still.height {
            let dy = sy + 14;
            if dy >= h - 4 {
                continue;
            }
            for sx in 4..(still.width - 4) {
                let src_px = still.rgba_pixels[(sy * still.width + sx) as usize];
                if src_px[3] != 0 {
                    pixels[(dy * w + sx) as usize] = src_px;
                }
            }
        }
    } else {
        let box_h = h.saturating_sub(28);
        let box_w = (still.width * box_h) / still.height.max(1);
        let off_x = (w.saturating_sub(box_w)) / 2;
        let off_y = 20;
        for dy in 0..box_h {
            let sy = (dy * still.height) / box_h.max(1);
            for dx in 0..box_w {
                let sx = (dx * still.width) / box_w.max(1);
                let src_px = still.rgba_pixels[(sy * still.width + sx) as usize];
                if src_px[3] != 0 && off_x + dx < w - 4 && off_y + dy < h - 4 {
                    pixels[((off_y + dy) * w + (off_x + dx)) as usize] = src_px;
                }
            }
        }
    }

    // Bottom-right 5-stage evolution progress pills
    let stages = ["1.CALF", "2.YRLG", "3.ADOL", "4.MATR", "5.BULL"];
    let active_idx = if bio.commits >= 2500 {
        4
    } else if bio.commits >= 1200 {
        3
    } else if bio.commits >= 500 {
        2
    } else if bio.commits >= 150 {
        1
    } else {
        0
    };
    let mut sx = 148_u32;
    let sy = h - 13;
    for (idx, label) in stages.iter().enumerate() {
        let col = if idx == active_idx {
            coat.cream[3]
        } else if idx < active_idx {
            coat.belly[2]
        } else {
            coat.armor[2]
        };
        draw_pixel_string(&mut pixels, w, h, sx, sy, label, col);
        sx += (label.len() as u32) * 4 + 6;
    }

    pixels
}

fn draw_pixel_string(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    start_x: u32,
    start_y: u32,
    text: &str,
    color: [u8; 4],
) {
    let mut cursor_x = start_x;
    for ch in text.chars() {
        let glyph = glyph_3x5(ch);
        for (row_idx, &row_bits) in glyph.iter().enumerate() {
            for col_idx in 0..3_u32 {
                if (row_bits >> (2 - col_idx)) & 1 == 1 {
                    set_outlined_pixel(
                        rgba_pixels,
                        w,
                        h,
                        cursor_x + col_idx,
                        start_y + row_idx as u32,
                        color,
                    );
                }
            }
        }
        cursor_x += 4;
    }
}

fn set_outlined_pixel(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    px: u32,
    py: u32,
    color: [u8; 4],
) {
    if px == 0 || px >= w - 1 || py == 0 || py >= h - 1 {
        return;
    }
    // 1px dark outline around text pixels so it reads crisply on both light and dark GitHub themes
    for dy in -1_i32..=1 {
        for dx in -1_i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = (px as i32 + dx) as u32;
            let ny = (py as i32 + dy) as u32;
            let n_idx = (ny * w + nx) as usize;
            if rgba_pixels[n_idx][3] == 0 {
                rgba_pixels[n_idx] = OUTLINE_COLOR;
            }
        }
    }
    rgba_pixels[(py * w + px) as usize] = color;
}

/// Compact 3x5 pixel-art bitmap font for uppercase letters, digits, and punctuation.
fn glyph_3x5(ch: char) -> [u8; 5] {
    match ch.to_ascii_uppercase() {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b110, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b011, 0b001],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b011, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        ':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}

/// Render a portrait (`240x300` native) breaching loop where the Tulkun surges out of the water,
/// arches along a smooth parabolic trajectory, banks gracefully over the apex, and dives back in.
/// Jump arc height, horizontal span, dive depth, and splash scale grow with the Tulkun's stage.
fn render_breach_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    frame_index: u32,
) -> TulkunFrame {
    let (w, h) = CameraView::Breach.dimensions();
    let mut rgba_pixels = vec![[0_u8; 4]; (w * h) as usize];

    let effective_commits = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let bio = TulkunBiology::from_commits(effective_commits);

    let t = f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT);
    let loop_turn = TAU * t;
    let water_y = f64::from(h) * 0.56;

    let fit_scale = (f64::from(w) * 0.72 / bio.body_len).min(1.0);
    let breach_power = bio.growth.powf(1.15);
    let roll = (loop_turn - 0.35).sin() * 0.35;
    let (spine, parts, exit_x, entry_x, exit_t, entry_t) = build_breach_pose(
        &bio,
        t,
        f64::from(w),
        f64::from(h),
        water_y,
        fit_scale,
        roll,
    );

    let mut min_x = w as usize;
    let mut min_y = h as usize;
    let mut max_x = 0_usize;
    let mut max_y = 0_usize;
    for p in &spine {
        let mr = p.r_top.max(p.r_bot) + 3.0;
        min_x = min_x.min((p.x - mr).floor().max(1.0) as usize);
        min_y = min_y.min((p.y - mr).floor().max(1.0) as usize);
        max_x = max_x.max(((p.x + mr).ceil() as usize).min(w as usize - 2));
        max_y = max_y.max(((p.y + mr).ceil() as usize).min(h as usize - 2));
    }
    for part in &parts {
        for p in &part.pts {
            min_x = min_x.min((p.x - p.r - 3.0).floor().max(1.0) as usize);
            min_y = min_y.min((p.y - p.r - 3.0).floor().max(1.0) as usize);
            max_x = max_x.max(((p.x + p.r + 3.0).ceil() as usize).min(w as usize - 2));
            max_y = max_y.max(((p.y + p.r + 3.0).ceil() as usize).min(h as usize - 2));
        }
    }

    let light = [-0.30, -0.62, 0.72];

    if min_x <= max_x && min_y <= max_y {
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let sx = px as f64 + 0.5;
                let sy = py as f64 + 0.5;
                let p_idx = py * (w as usize) + px;

                let mut painted = false;
                for part in parts.iter().filter(|p| p.z > 0) {
                    if let Some(s) = sample_chain(&part.pts, sx, sy) {
                        rgba_pixels[p_idx] =
                            shade_breach_part(part, &s, &bio, coat, &light, px as u32, py as u32);
                        painted = true;
                        break;
                    }
                }
                if painted {
                    continue;
                }

                if let Some(b) = sample_chain(&spine, sx, sy) {
                    if bio.bull_phase > 0.35
                        && b.u > 0.08
                        && b.u < 0.18
                        && b.ny < -0.55
                        && (b.u - 0.08) / 0.10 < 0.65 * bio.bull_phase
                    {
                        continue;
                    }

                    let mut ramp = if bio.maturity < 0.38 {
                        &coat.belly
                    } else {
                        &coat.armor
                    };

                    let is_ventral = b.ny > 0.12;
                    if is_ventral {
                        ramp = if bio.maturity < 0.55 || b.u < 0.35 {
                            &coat.cream
                        } else {
                            &coat.belly
                        };
                    }
                    if b.u < 0.18 && b.ny < -0.38 {
                        ramp = if bio.female_phase > 0.3 && bio.bull_phase < 0.4 && b.u < 0.04 {
                            &coat.crest_tip
                        } else {
                            &coat.crest_core
                        };
                    }
                    if b.u > 0.03 && b.u < 0.22 && b.ny > -0.15 && b.ny < 0.68 {
                        let tooth = ((b.u - 0.03) * bio.jaw_tooth_count * 32.0).sin();
                        ramp = if b.ny > 0.15 + tooth.max(0.0) * 0.32 {
                            &coat.cream
                        } else if bio.maturity < 0.38 {
                            &coat.belly
                        } else {
                            &coat.armor
                        };
                    }
                    if !is_ventral && b.u > 0.18 {
                        let swirl =
                            (b.u * 34.0 - b.ny * 5.0).sin() + 0.5 * (b.u * 19.0 + b.ny * 7.0).cos();
                        let threshold = lerp(0.15, 1.18, bio.maturity);
                        if swirl > threshold {
                            ramp = &coat.cream;
                        }
                    }
                    if (b.u - 0.185).abs() * bio.body_len * fit_scale < 2.2
                        && (b.ny - 0.02).abs() * b.active_r < 2.2
                    {
                        rgba_pixels[p_idx] = [240, 175, 95, 255];
                        continue;
                    }

                    if b.dist > b.active_r - 0.8 {
                        rgba_pixels[p_idx] = ramp[0];
                        continue;
                    }

                    let nz = (1.0 - (b.nx * b.nx + b.ny * b.ny)).max(0.0).sqrt();
                    let bright =
                        0.24 + 0.74 * (b.nx * light[0] + b.ny * light[1] + nz * light[2]).max(0.0);
                    rgba_pixels[p_idx] = choose_shade(ramp, bright, px as u32, py as u32);
                    continue;
                }

                for part in parts.iter().filter(|p| p.z < 0) {
                    if let Some(s) = sample_chain(&part.pts, sx, sy) {
                        rgba_pixels[p_idx] =
                            shade_breach_part(part, &s, &bio, coat, &light, px as u32, py as u32);
                        break;
                    }
                }
            }
        }

        // 1px Dark Pixel-Art Outline Pass around the Tulkun
        let orig = rgba_pixels.clone();
        let stride = w as usize;
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let idx = py * stride + px;
                if orig[idx][3] != 0 {
                    continue;
                }
                if orig[idx - 1][3] != 0
                    || orig[idx + 1][3] != 0
                    || orig[idx - stride][3] != 0
                    || orig[idx + stride][3] != 0
                {
                    rgba_pixels[idx] = OUTLINE_COLOR;
                }
            }
        }
    }

    // Underwater attenuation below waterline + animated surface waves & splash plumes
    paint_breach_water_and_splash(
        &mut rgba_pixels,
        w,
        h,
        water_y,
        t,
        loop_turn,
        exit_x,
        entry_x,
        exit_t,
        entry_t,
        breach_power,
        coat,
    );

    TulkunFrame {
        width: w,
        height: h,
        rgba_pixels,
    }
}
/// Smooth C-infinity closed loop path for a realistic whale/Tulkun breach:
/// - `phase in [0, 1)` wraps seamlessly (`P(0) == P(1)`).
/// - Wide, natural ballistic arc whose jump height, leap width, and dive depth scale by `breach_power`
///   (`0.0` gentle surface hop for Stage 1 baby calves up to `1.0` towering full breach for Stage 5 bulls).
fn breach_path_raw(phase: f64, w: f64, h: f64, water_y: f64, breach_power: f64) -> (f64, f64) {
    let p = phase.rem_euclid(1.0);
    let cx = w * 0.50;
    let rx = w * lerp(0.18, 0.30, breach_power);
    let jump_h = h * lerp(0.14, 0.36, breach_power);
    let dive_d = h * lerp(0.24, 0.34, breach_power);
    let deep_y = water_y + dive_d;

    if p < 0.30 {
        let u = p / 0.30;
        let x = lerp(cx + rx * 0.72, cx - rx * 0.72, u);
        let y = deep_y + (u * TAU).sin() * (dive_d * 0.08);
        (x, y)
    } else if p < 0.44 {
        let u = (p - 0.30) / 0.14;
        cubic_bezier_2d(
            (cx - rx * 0.72, deep_y),
            (cx - rx * 1.10, deep_y),
            (cx - rx * 1.05, water_y + dive_d * 0.35),
            (cx - rx * 0.88, water_y),
            u,
        )
    } else if p < 0.78 {
        let u = (p - 0.44) / 0.34;
        cubic_bezier_2d(
            (cx - rx * 0.88, water_y),
            (cx - rx * 0.54, water_y - jump_h * 1.32),
            (cx + rx * 0.54, water_y - jump_h * 1.32),
            (cx + rx * 0.88, water_y),
            u,
        )
    } else {
        let u = (p - 0.78) / 0.22;
        cubic_bezier_2d(
            (cx + rx * 0.88, water_y),
            (cx + rx * 1.08, water_y + dive_d * 0.45),
            (cx + rx * 1.10, deep_y),
            (cx + rx * 0.72, deep_y),
            u,
        )
    }
}

/// Arc-length lookup table for `breach_path_raw` so spine nodes are spaced by exact pixel distance
/// (preventing any stretching or squashing as the Tulkun moves around tight vs. wide parts of the curve).
struct BreachArcTable {
    pts: Vec<(f64, f64)>,
    cum_len: Vec<f64>,
    total_len: f64,
    exit_t: f64,
    entry_t: f64,
}

impl BreachArcTable {
    fn new(w: f64, h: f64, water_y: f64, breach_power: f64) -> Self {
        const N: usize = 256;
        let mut pts = Vec::with_capacity(N + 1);
        let mut cum_len = Vec::with_capacity(N + 1);
        let mut total = 0.0;
        let mut prev = breach_path_raw(0.0, w, h, water_y, breach_power);
        pts.push(prev);
        cum_len.push(0.0);
        for i in 1..=N {
            let p = breach_path_raw(i as f64 / N as f64, w, h, water_y, breach_power);
            total += (p.0 - prev.0).hypot(p.1 - prev.1);
            pts.push(p);
            cum_len.push(total);
            prev = p;
        }
        let exit_idx = ((N as f64) * 0.44).round() as usize;
        let entry_idx = ((N as f64) * 0.78).round() as usize;
        let exit_t = cum_len[exit_idx] / total.max(1e-6);
        let entry_t = cum_len[entry_idx] / total.max(1e-6);
        Self {
            pts,
            cum_len,
            total_len: total,
            exit_t,
            entry_t,
        }
    }

    fn point_at_dist(&self, dist: f64) -> (f64, f64) {
        let d = dist.rem_euclid(self.total_len);
        let idx = self
            .cum_len
            .partition_point(|&c| c <= d)
            .saturating_sub(1)
            .min(self.pts.len() - 2);
        let d0 = self.cum_len[idx];
        let d1 = self.cum_len[idx + 1];
        let seg = (d1 - d0).max(1e-6);
        let frac = ((d - d0) / seg).clamp(0.0, 1.0);
        let a = self.pts[idx];
        let b = self.pts[idx + 1];
        (a.0 + (b.0 - a.0) * frac, a.1 + (b.1 - a.1) * frac)
    }
}

fn build_breach_pose(
    bio: &TulkunBiology,
    t: f64,
    w: f64,
    h: f64,
    water_y: f64,
    fit_scale: f64,
    roll: f64,
) -> (Vec<SpineNode>, Vec<AppendagePart>, f64, f64, f64, f64) {
    let body_len = bio.body_len * fit_scale;
    let max_radius = bio.max_radius * fit_scale;
    let n_pts = (body_len.round() as usize).max(40);
    let mut spine = Vec::with_capacity(n_pts);

    let breach_power = bio.growth.powf(1.15);
    let arc = BreachArcTable::new(w, h, water_y, breach_power);
    let head_dist = t.rem_euclid(1.0) * arc.total_len;

    for i in 0..n_pts {
        let u = i as f64 / (n_pts - 1) as f64;
        let (x, y) = arc.point_at_dist(head_dist - u * body_len);

        let (r_top, r_bot) = if u < 0.24 {
            let hu = u / 0.24;
            let base_top = max_radius * lerp(0.38, 0.92, hu.powf(0.55));
            let calf_bump = (hu * PI).sin() * (max_radius * 0.16);
            let fem_wedge = (1.0 - hu).max(0.0).powf(1.2)
                * ((hu * 4.0).min(1.0) * FRAC_PI_2).sin()
                * (max_radius * 0.65);
            let bull_crest = if hu < 0.45 {
                ((hu / 0.45) * FRAC_PI_2).sin() * (max_radius * 1.35)
            } else {
                (((1.0 - hu) / 0.55).max(0.0)).powf(1.6) * (max_radius * 0.75)
            };
            let crest_add = calf_bump * (1.0 - bio.female_phase)
                + fem_wedge * bio.female_phase * (1.0 - bio.bull_phase * 0.4)
                + bull_crest * bio.bull_phase;
            let bot = max_radius * lerp(0.32, 0.96, ((hu * 1.3).min(1.0) * FRAC_PI_2).sin());
            (base_top + crest_add, bot)
        } else if u < 0.68 {
            let mu = (u - 0.24) / 0.44;
            let env = (mu * PI * 0.48).cos();
            (max_radius * 0.95 * env, max_radius * 0.98 * env)
        } else {
            let tu = (u - 0.68) / 0.32;
            let taper = lerp(0.48, 0.13, tu.powf(0.85));
            (max_radius * taper, max_radius * taper)
        };

        spine.push(SpineNode {
            x,
            y,
            r_top: r_top.max(1.2),
            r_bot: r_bot.max(1.2),
            r: (r_top + r_bot) * 0.5,
            u,
        });
    }

    // Helper: get spine node and local forward/normal unit vectors at normalized position `u`
    let frame_at = |u_val: f64| -> (SpineNode, f64, f64, f64, f64) {
        let idx = ((u_val * (spine.len() - 1) as f64).round() as usize).min(spine.len() - 1);
        let p = spine[idx];
        let prev = spine[idx.saturating_sub(1)];
        let next = spine[(idx + 1).min(spine.len() - 1)];
        // Forward vector points from tail (next) toward head (prev)
        let fx = prev.x - next.x;
        let fy = prev.y - next.y;
        let flen = fx.hypot(fy).max(1e-6);
        let tx = fx / flen;
        let ty = fy / flen;
        // Outward normal (ventral/belly side when moving left-to-right over the arc)
        let nx = -ty;
        let ny = tx;
        (p, tx, ty, nx, ny)
    };

    let mut parts = Vec::new();
    let fin_scale = bio.fin_stubbiness;
    let loop_turn = t * TAU;
    // Realistic hydrodynamic wing sweep: tucked back during surge/dive, flared wide at the apex
    let apex_flare = (loop_turn.sin()).max(0.0);
    let wing_sweep_back = lerp(0.42, 0.18, apex_flare);
    let wing_outward = lerp(0.62, 1.02, apex_flare);
    let wing_feather = (loop_turn * 2.0 - 0.7).sin() * (max_radius * 0.24);
    let bank = roll.sin();

    // Near-side (foreground) pectoral scythe-wing (sweeps naturally in local whale coordinates)
    let (m_pt, mtx, mty, mnx, mny) = frame_at(0.36);
    let wing_len = max_radius * 3.45 * fin_scale;
    let near_spread = (0.85 + 0.15 * bank) * wing_outward;
    parts.push(AppendagePart {
        z: 3,
        kind: PartKind::MainWing,
        pts: vec![
            pt_node(
                m_pt.x + mnx * m_pt.r_bot * 0.45,
                m_pt.y + mny * m_pt.r_bot * 0.45,
                max_radius * 0.44,
                0.0,
            ),
            pt_node(
                m_pt.x - mtx * (wing_len * (0.18 + wing_sweep_back * 0.35))
                    + mnx * (m_pt.r_bot * 0.45 + wing_len * 0.42 * near_spread),
                m_pt.y - mty * (wing_len * (0.18 + wing_sweep_back * 0.35))
                    + mny * (m_pt.r_bot * 0.45 + wing_len * 0.42 * near_spread)
                    - mnx * wing_feather * 0.25,
                max_radius * 0.36,
                0.33,
            ),
            pt_node(
                m_pt.x - mtx * (wing_len * (0.55 + wing_sweep_back * 0.55))
                    + mnx * (m_pt.r_bot * 0.35 + wing_len * 0.74 * near_spread),
                m_pt.y - mty * (wing_len * (0.55 + wing_sweep_back * 0.55))
                    + mny * (m_pt.r_bot * 0.35 + wing_len * 0.74 * near_spread)
                    - mnx * wing_feather * 0.65,
                max_radius * 0.22,
                0.66,
            ),
            pt_node(
                m_pt.x - mtx * (wing_len * (0.92 + wing_sweep_back * 0.65))
                    + mnx * (m_pt.r_bot * 0.25 + wing_len * 0.88 * near_spread),
                m_pt.y - mty * (wing_len * (0.92 + wing_sweep_back * 0.65))
                    + mny * (m_pt.r_bot * 0.25 + wing_len * 0.88 * near_spread)
                    - mnx * wing_feather,
                1.1,
                1.0,
            ),
        ],
    });

    // Far-side (background) pectoral wing foreshortened behind the body
    let far_spread = 0.52 - 0.15 * bank;
    parts.push(AppendagePart {
        z: -3,
        kind: PartKind::MainWing,
        pts: vec![
            pt_node(
                m_pt.x - mnx * m_pt.r_top * 0.35,
                m_pt.y - mny * m_pt.r_top * 0.35,
                max_radius * 0.34,
                0.0,
            ),
            pt_node(
                m_pt.x - mtx * (wing_len * 0.28) - mnx * (wing_len * 0.45 * far_spread),
                m_pt.y - mty * (wing_len * 0.28) - mny * (wing_len * 0.45 * far_spread),
                max_radius * 0.24,
                0.5,
            ),
            pt_node(
                m_pt.x - mtx * (wing_len * 0.72) - mnx * (wing_len * 0.65 * far_spread),
                m_pt.y - mty * (wing_len * 0.72) - mny * (wing_len * 0.65 * far_spread),
                1.0,
                1.0,
            ),
        ],
    });

    // Opercular fin + long trailing kuru neural whip (curving along wake)
    let (op_pt, otx, oty, onx, ony) = frame_at(0.24);
    let op_len = max_radius * 1.35 * fin_scale;
    parts.push(AppendagePart {
        z: 2,
        kind: PartKind::Opercular,
        pts: vec![
            pt_node(
                op_pt.x + onx * op_pt.r_bot * 0.45,
                op_pt.y + ony * op_pt.r_bot * 0.45,
                max_radius * 0.24,
                0.0,
            ),
            pt_node(
                op_pt.x - otx * op_len * 0.48 + onx * (op_pt.r_bot * 0.5 + op_len * 0.55),
                op_pt.y - oty * op_len * 0.48 + ony * (op_pt.r_bot * 0.5 + op_len * 0.55),
                max_radius * 0.19,
                0.5,
            ),
            pt_node(
                op_pt.x - otx * op_len * 0.85 + onx * (op_pt.r_bot * 0.4 + op_len * 0.75),
                op_pt.y - oty * op_len * 0.85 + ony * (op_pt.r_bot * 0.4 + op_len * 0.75),
                1.0,
                1.0,
            ),
        ],
    });

    if bio.kuru_scale > 0.05 {
        let k_len = max_radius * 2.6 * bio.kuru_scale;
        parts.push(AppendagePart {
            z: 1,
            kind: PartKind::Kuru,
            pts: vec![
                pt_node(
                    op_pt.x - otx * 2.0 + onx * op_pt.r_bot * 0.6,
                    op_pt.y - oty * 2.0 + ony * op_pt.r_bot * 0.6,
                    1.1,
                    0.0,
                ),
                pt_node(
                    op_pt.x - otx * k_len * 0.6 + onx * (op_pt.r_bot * 0.75 + k_len * 0.25),
                    op_pt.y - oty * k_len * 0.6 + ony * (op_pt.r_bot * 0.75 + k_len * 0.25),
                    0.9,
                    0.5,
                ),
                pt_node(
                    op_pt.x - otx * k_len * 1.15 + onx * (op_pt.r_bot * 0.65 + k_len * 0.18),
                    op_pt.y - oty * k_len * 1.15 + ony * (op_pt.r_bot * 0.65 + k_len * 0.18)
                        - wing_feather * 0.5,
                    0.7,
                    1.0,
                ),
            ],
        });
    }

    // Crimson lower-jaw scoop for mature female / bull Tulkuns (like Payakan image 1)
    if bio.female_phase > 0.2 || bio.bull_phase > 0.2 {
        let (j_pt, jtx, jty, jnx, jny) = frame_at(0.06);
        let j_len = max_radius * 0.85 * bio.female_phase.max(bio.bull_phase);
        parts.push(AppendagePart {
            z: 2,
            kind: PartKind::CrimsonScoop,
            pts: vec![
                pt_node(
                    j_pt.x + jnx * 1.5,
                    j_pt.y + jny * 1.5,
                    max_radius * 0.22,
                    0.0,
                ),
                pt_node(
                    j_pt.x + jtx * j_len * 0.35 + jnx * (j_len * 0.65),
                    j_pt.y + jty * j_len * 0.35 + jny * (j_len * 0.65),
                    max_radius * 0.14,
                    0.5,
                ),
                pt_node(
                    j_pt.x + jtx * j_len * 0.18 + jnx * (j_len * 1.05),
                    j_pt.y + jty * j_len * 0.18 + jny * (j_len * 1.05),
                    0.9,
                    1.0,
                ),
            ],
        });
    }

    // Caudal tail flukes aligned to the tail tangent
    let (c_pt, ctx_dir, cty_dir, cnx, cny) = frame_at(0.96);
    let c_len = max_radius * 2.1 * fin_scale;
    for side in [-1.0_f64, 1.0_f64] {
        parts.push(AppendagePart {
            z: if side > 0.0 { 2 } else { -2 },
            kind: PartKind::Fluke,
            pts: vec![
                pt_node(c_pt.x, c_pt.y, max_radius * 0.24, 0.0),
                pt_node(
                    c_pt.x - ctx_dir * c_len * 0.55 + cnx * side * c_len * 0.36,
                    c_pt.y - cty_dir * c_len * 0.55 + cny * side * c_len * 0.36,
                    max_radius * 0.30,
                    0.5,
                ),
                pt_node(
                    c_pt.x - ctx_dir * c_len * 1.02 + cnx * side * c_len * 0.58,
                    c_pt.y - cty_dir * c_len * 1.02 + cny * side * c_len * 0.58,
                    1.0,
                    1.0,
                ),
            ],
        });
    }

    parts.sort_by_key(|p| -p.z);
    let (exit_x, _) = breach_path_raw(0.44, w, h, water_y, breach_power);
    let (entry_x, _) = breach_path_raw(0.78, w, h, water_y, breach_power);
    (spine, parts, exit_x, entry_x, arc.exit_t, arc.entry_t)
}

fn shade_breach_part(
    part: &AppendagePart,
    s: &SampleHit,
    bio: &TulkunBiology,
    coat: &TulkunCoat,
    light: &[f64; 3],
    px: u32,
    py: u32,
) -> [u8; 4] {
    let is_rim = s.dist > s.active_r - 0.7 && s.active_r > 1.6;
    let ramp = match part.kind {
        PartKind::MainWing | PartKind::Opercular => {
            if s.u > 0.62 || s.lat_frac.abs() > 0.38 {
                &coat.cream
            } else if bio.maturity < 0.4 {
                &coat.belly
            } else {
                &coat.armor
            }
        }
        PartKind::Fluke => {
            let fluke_darken = smooth_noise(s.u * 6.0, s.lat_frac * 4.0, 55);
            if fluke_darken < bio.maturity * 1.15 {
                if bio.maturity < 0.45 {
                    &coat.belly
                } else {
                    &coat.armor
                }
            } else {
                &coat.cream
            }
        }
        PartKind::CrimsonScoop => &coat.crest_core,
        PartKind::Kuru => &coat.belly,
        PartKind::AuxFlipper => {
            if bio.maturity < 0.35 {
                &coat.belly
            } else {
                &coat.armor
            }
        }
    };
    if is_rim {
        return ramp[0];
    }
    let nz = (1.0 - (s.nx * s.nx + s.ny * s.ny)).max(0.0).sqrt();
    let bright = 0.26 + 0.72 * (s.nx * light[0] + s.ny * light[1] + nz * light[2]).max(0.0);
    choose_shade(ramp, bright, px, py)
}

#[allow(clippy::too_many_arguments)]
fn paint_breach_water_and_splash(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    water_y: f64,
    t: f64,
    loop_turn: f64,
    exit_x: f64,
    entry_x: f64,
    exit_t: f64,
    entry_t: f64,
    breach_power: f64,
    coat: &TulkunCoat,
) {
    let wy_base = water_y.round() as i32;

    // 1. Fade submerged Tulkun silhouette smoothly below the waterline (transparent ocean, no blocky fill)
    for px in 0..w {
        let xf = f64::from(px);
        let wave_main =
            (xf * 0.08 + loop_turn * 2.0).sin() * 2.2 + (xf * 0.19 - loop_turn * 1.0).cos() * 0.9;
        let surf_y = wy_base + wave_main.round() as i32;

        for py in (surf_y.max(0) as u32)..h {
            let pyi = py as i32;
            let idx = (py * w + px) as usize;
            if pyi > surf_y && rgba_pixels[idx][3] != 0 {
                let depth = ((f64::from(pyi - surf_y)) / 42.0).clamp(0.0, 1.0);
                let alpha = ((1.0 - depth * 0.82) * 195.0) as u8;
                let [r, g, b, _] = rgba_pixels[idx];
                rgba_pixels[idx] = [
                    (f64::from(r) * 0.30 + 12.0) as u8,
                    (f64::from(g) * 0.50 + 34.0) as u8,
                    (f64::from(b) * 0.65 + 58.0) as u8,
                    alpha,
                ];
            }
        }

        // 2. Stylized crisp pixel-art ocean wave ribbons (3 layered crests, clean on light & dark themes)
        let draw_wave_px = |pixels: &mut [[u8; 4]], y: i32, col: [u8; 4]| {
            if y >= 1 && y < h as i32 - 1 {
                pixels[(y as u32 * w + px) as usize] = col;
            }
        };

        // Main foreground wave crest (2px foam + teal body)
        let foam = (xf * 0.14 + loop_turn * 2.0).sin() > -0.10;
        draw_wave_px(
            rgba_pixels,
            surf_y,
            if foam { coat.cream[3] } else { coat.belly[3] },
        );
        draw_wave_px(rgba_pixels, surf_y + 1, coat.belly[2]);

        // Secondary ripple ribbons below the main crest
        let r1 = surf_y + 6 + ((xf * 0.10 - loop_turn * 1.5).sin() * 1.4).round() as i32;
        if (xf * 0.09 + loop_turn).cos() > -0.25 {
            draw_wave_px(rgba_pixels, r1, coat.belly[2]);
        }
        let r2 = surf_y + 13 + ((xf * 0.08 + loop_turn * 1.0).cos() * 1.4).round() as i32;
        if (xf * 0.07 - loop_turn).sin() > 0.05 {
            draw_wave_px(rgba_pixels, r2, coat.belly[1]);
        }
    }

    // 3. Frothy pixel-art splash curtains & ballistic droplets at breach exit and dive entry
    let splash_scale = lerp(0.45, 1.0, breach_power);
    let droplets = lerp(20.0, 48.0, breach_power).round() as usize;
    let draw_splash = |pixels: &mut [[u8; 4]], cx: f64, phase: f64| {
        if !(0.0..=1.0).contains(&phase) {
            return;
        }
        let intensity = (phase * PI).sin();
        let spread = (16.0 + phase * 26.0) * splash_scale;
        let height = 38.0 * intensity * splash_scale;

        let ring_r = ((12.0 + phase * 22.0) * splash_scale).round() as i32;
        for dx in -ring_r..=ring_r {
            let sx = cx.round() as i32 + dx;
            if sx >= 1 && sx < (w as i32 - 1) && (dx.abs() % 2 == 0 || dx.abs() > ring_r - 3) {
                let wave = ((f64::from(sx) * 0.08 + loop_turn * 2.0).sin() * 2.2).round() as i32;
                let sy = (wy_base + wave).clamp(1, h as i32 - 2);
                pixels[(sy as u32 * w + sx as u32) as usize] = coat.cream[3];
            }
        }

        let denom = droplets.saturating_sub(1).max(1) as f64;
        for k in 0..droplets {
            let fk = (k as f64 / denom) * 2.0 - 1.0;
            let jitter = smooth_noise(fk * 7.0, phase * 5.0, 91 + k as u64) * 8.0 * splash_scale;
            let dx = fk * spread;
            let dy =
                -height * (1.0 - fk * fk * 0.68) - jitter + phase * phase * 20.0 * splash_scale;
            let sx = (cx + dx).round() as i32;
            let sy = (water_y + dy).round() as i32;
            if sx >= 1 && sx < (w as i32 - 1) && sy >= 1 && sy < (h as i32 - 1) {
                let col = if k % 3 == 0 {
                    coat.cream[3]
                } else if k % 3 == 1 {
                    coat.cream[2]
                } else {
                    coat.belly[3]
                };
                pixels[(sy as u32 * w + sx as u32) as usize] = col;
                if k % 2 == 0 && sy + 1 < h as i32 - 1 {
                    pixels[((sy + 1) as u32 * w + sx as u32) as usize] = coat.belly[3];
                }
            }
        }
    };

    let exit_start = (exit_t - 0.04).max(0.0);
    let splash_dur = 0.26;
    if t >= exit_start && t <= exit_start + splash_dur {
        draw_splash(rgba_pixels, exit_x, (t - exit_start) / splash_dur);
    }
    let entry_start = (entry_t - 0.04).max(0.45);
    if t >= entry_start && t <= entry_start + splash_dur {
        draw_splash(rgba_pixels, entry_x, (t - entry_start) / splash_dur);
    }
}

#[derive(Clone, Copy)]
struct BladeSample {
    x: f64,
    y: f64,
    s: f64,
    pos_half: f64,
    neg_half: f64,
    ux: f64,
    uy: f64,
    nx: f64,
    ny: f64,
}

struct CurvedBlade {
    samples: Vec<BladeSample>,
    bbox_pts: Vec<SpineNode>,
    z: i32,
    zone: f64,
}

struct BladeHit {
    s: f64,
    norm_lat: f64,
    edge_dist: f64,
}

fn smooth_band(e0: f64, e1: f64, x: f64) -> f64 {
    smooth_step((x - e0) / (e1 - e0))
}

fn cubic_bezier_2d(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    t: f64,
) -> (f64, f64) {
    let mt = 1.0 - t;
    let mt2 = mt * mt;
    let t2 = t * t;
    let x = mt2 * mt * p0.0 + 3.0 * mt2 * t * p1.0 + 3.0 * mt * t2 * p2.0 + t2 * t * p3.0;
    let y = mt2 * mt * p0.1 + 3.0 * mt2 * t * p1.1 + 3.0 * mt * t2 * p2.1 + t2 * t * p3.1;
    (x, y)
}

fn spine_frame_at(spine: &[SpineNode], u_target: f64) -> (f64, f64, f64, f64, f64, f64, f64, f64) {
    for win in spine.windows(2) {
        let a = win[0];
        let b = win[1];
        if u_target >= a.u && u_target <= b.u {
            let t = ((u_target - a.u) / (b.u - a.u).max(1e-6)).clamp(0.0, 1.0);
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            let len = dx.hypot(dy).max(1.0);
            let tx = dx / len;
            let ty = dy / len;
            return (
                lerp(a.x, b.x, t),
                lerp(a.y, b.y, t),
                lerp(a.r, b.r, t),
                lerp(a.r_top, b.r_top, t),
                lerp(a.r_bot, b.r_bot, t),
                tx,
                ty,
                -ty,
            );
        }
    }
    let last = spine[spine.len() - 1];
    let prev = spine[spine.len().saturating_sub(2)];
    let dx = last.x - prev.x;
    let dy = last.y - prev.y;
    let len = dx.hypot(dy).max(1.0);
    let tx = dx / len;
    let ty = dy / len;
    (last.x, last.y, last.r, last.r_top, last.r_bot, tx, ty, -ty)
}

fn leaf_half_profile(s: f64, base_r: f64, peak_r: f64, peak_s: f64, stalk_end: f64) -> f64 {
    if s < stalk_end {
        lerp(base_r, base_r * 1.15, smooth_step(s / stalk_end))
    } else if s < peak_s {
        let span = (peak_s - stalk_end).max(0.05);
        lerp(base_r * 1.15, peak_r, smooth_step((s - stalk_end) / span))
    } else {
        let tail = ((s - peak_s) / (1.0 - peak_s).max(0.05)).clamp(0.0, 1.0);
        peak_r * (1.0 - tail.powf(1.25))
    }
}

#[allow(clippy::too_many_arguments)]
fn build_curved_blade(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    pos_fn: impl Fn(f64) -> f64,
    neg_fn: impl Fn(f64) -> f64,
    z: i32,
    zone: f64,
) -> CurvedBlade {
    let steps = 22_usize;
    let mut samples = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let s = i as f64 / steps as f64;
        let (x, y) = cubic_bezier_2d(p0, p1, p2, p3, s);
        samples.push(BladeSample {
            x,
            y,
            s,
            pos_half: pos_fn(s).max(0.45),
            neg_half: neg_fn(s).max(0.45),
            ux: 1.0,
            uy: 0.0,
            nx: 0.0,
            ny: 1.0,
        });
    }
    for i in 0..=steps {
        let a = samples[i.saturating_sub(1)];
        let b = samples[(i + 1).min(steps)];
        let tx = b.x - a.x;
        let ty = b.y - a.y;
        let len = tx.hypot(ty).max(1.0);
        samples[i].ux = tx / len;
        samples[i].uy = ty / len;
        samples[i].nx = -ty / len;
        samples[i].ny = tx / len;
    }
    let mut bbox_pts = Vec::with_capacity(samples.len() * 2);
    for smp in &samples {
        bbox_pts.push(pt_node(
            smp.x + smp.nx * smp.pos_half,
            smp.y + smp.ny * smp.pos_half,
            1.0,
            smp.s,
        ));
        bbox_pts.push(pt_node(
            smp.x - smp.nx * smp.neg_half,
            smp.y - smp.ny * smp.neg_half,
            1.0,
            smp.s,
        ));
    }
    CurvedBlade {
        samples,
        bbox_pts,
        z,
        zone,
    }
}

fn sample_curved_blade(blade: &CurvedBlade, sx: f64, sy: f64) -> Option<BladeHit> {
    let mut best_dist2 = f64::INFINITY;
    let mut hit = None;
    for win in blade.samples.windows(2) {
        let a = win[0];
        let b = win[1];
        let vx = b.x - a.x;
        let vy = b.y - a.y;
        let l2 = vx * vx + vy * vy;
        let t = if l2 > 1e-8 {
            (((sx - a.x) * vx + (sy - a.y) * vy) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = a.x + vx * t;
        let cy = a.y + vy * t;
        let dx = sx - cx;
        let dy = sy - cy;
        let d2 = dx * dx + dy * dy;
        let pos_half = lerp(a.pos_half, b.pos_half, t);
        let neg_half = lerp(a.neg_half, b.neg_half, t);
        let max_r = pos_half.max(neg_half) * 1.18;
        if d2 > max_r * max_r {
            continue;
        }
        let nx = lerp(a.nx, b.nx, t);
        let ny = lerp(a.ny, b.ny, t);
        let n_len = nx.hypot(ny).max(1.0);
        let signed_lat = dx * (nx / n_len) + dy * (ny / n_len);
        let half_span = if signed_lat >= 0.0 {
            pos_half
        } else {
            neg_half
        };
        let ux = lerp(a.ux, b.ux, t);
        let uy = lerp(a.uy, b.uy, t);
        let along = (dx * ux + dy * uy).abs();
        let s = lerp(a.s, b.s, t);
        let end_cap = if s > 0.96 || s < 0.04 {
            half_span * 0.85
        } else {
            999.0
        };
        if signed_lat.abs() <= half_span && along <= end_cap && d2 < best_dist2 {
            best_dist2 = d2;
            hit = Some(BladeHit {
                s,
                norm_lat: signed_lat / half_span,
                edge_dist: half_span - signed_lat.abs(),
            });
        }
    }
    hit
}

fn apply_pixel_outline(rgba_pixels: &mut [[u8; 4]], w: u32, h: u32) {
    let stride = w as usize;
    let orig = rgba_pixels.to_vec();
    for py in 1..(h as usize - 1) {
        for px in 1..(w as usize - 1) {
            let idx = py * stride + px;
            if orig[idx][3] != 0 {
                continue;
            }
            if orig[idx - 1][3] != 0
                || orig[idx + 1][3] != 0
                || orig[idx - stride][3] != 0
                || orig[idx + stride][3] != 0
            {
                rgba_pixels[idx] = OUTLINE_COLOR;
            }
        }
    }
}

fn top_body_profile(u: f64, bio: &TulkunBiology, mr: f64) -> f64 {
    let is_calf = 1.0 - smooth_band(0.15, 0.55, bio.maturity);
    if u < 0.14 {
        let t = smooth_band(0.0, 0.14, u);
        mr * lerp(lerp(0.42, 0.76, t), lerp(0.55, 0.84, t), is_calf)
    } else if u < 0.36 {
        let t = smooth_band(0.14, 0.36, u);
        mr * lerp(0.76 + 0.08 * is_calf, 1.00 + 0.06 * is_calf, t)
    } else if u < 0.46 {
        mr * lerp(1.00 + 0.06 * is_calf, 0.92, smooth_band(0.36, 0.46, u))
    } else if u < 0.72 {
        mr * lerp(0.92, 0.40 + 0.04 * is_calf, smooth_band(0.46, 0.72, u))
    } else if u < 0.88 {
        mr * lerp(0.40 + 0.04 * is_calf, 0.19, smooth_band(0.72, 0.88, u))
    } else {
        mr * lerp(0.19, 0.11, smooth_band(0.88, 0.96, u))
    }
}

struct TopScene {
    spine: Vec<SpineNode>,
    hx: f64,
    hy: f64,
    htx: f64,
    hty: f64,
    hnx: f64,
    hny: f64,
    mr: f64,
    half_w: f64,
    nose_r: f64,
    crest_flare: f64,
    hull_pts: Vec<SpineNode>,
    spike_chains: Vec<Vec<SpineNode>>,
    aux_paddles: Vec<Vec<SpineNode>>,
    kuru_whips: Vec<Vec<SpineNode>>,
}

/// The top-view tail, drawn from a sketch: a narrow stem off the tail tip, shoulders sloping out
/// to a wide plate with rounded corners, a U-notched gap splitting it into two lobes, a thin slit
/// down each lobe making four tines, and a small notch at each tine's end. A traveling wave that
/// carries on from the body's own wave ripples it sideways, more toward the ends.
struct ForkTail {
    tip: (f64, f64),
    /// Unit vector pointing back along the tail.
    back: (f64, f64),
    /// Unit vector across the tail.
    across: (f64, f64),
    len: f64,
    mr: f64,
    phase: f64,
}

fn fork_tail(g: &TopScene, frame_index: u32) -> ForkTail {
    let phase = (f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT)) * TAU;
    let last = g.spine.len() - 1;
    // Rooted a fifth of the way up from the tail tip; paint_fork_tail drops the thin tail stock
    // behind the root, so the fork sits close to the body.
    let root = last - 8;
    let tip = g.spine[root];
    let (bx, by) = (tip.x - g.spine[root - 6].x, tip.y - g.spine[root - 6].y);
    let bl = bx.hypot(by).max(1.0);
    let back = (bx / bl, by / bl);
    let body_len = (g.spine[0].x - g.spine[last].x).abs().max(1.0);
    ForkTail {
        tip: (tip.x, tip.y),
        back,
        across: (-back.1, back.0),
        len: body_len * 0.5 / TOP_BODY_SHARE,
        mr: g.mr,
        phase,
    }
}

impl ForkTail {
    fn wave(&self, a: f64) -> f64 {
        let t = (a / self.len).clamp(0.0, 1.0);
        (4.4 + t * 4.0 - self.phase).sin() * self.mr * 0.3 * t
    }

    /// Whether the point `a` back from the tip and `l` across the tail's center line (with the
    /// wave already taken out) is inside the tail.
    fn contains_local(&self, a: f64, l: f64) -> bool {
        let len = self.len;
        let span = self.mr * 1.25;
        let stem_r = self.mr * 0.28;
        let gap = self.mr * 0.2;
        let slit = self.mr * 0.11;
        let l_abs = l.abs();
        if a < 0.0 || a > len || l_abs > span {
            return false;
        }
        // Stem, then the plate whose top edge slopes down toward the outer corners.
        let stem_end = len * 0.1;
        let plate_top = stem_end + len * 0.06 * (l_abs / span);
        if a < plate_top {
            return l_abs <= stem_r;
        }
        let corner_r = len * 0.06;
        let corner_a = stem_end + len * 0.06 + corner_r;
        if a < corner_a && l_abs > span - corner_r {
            return (l_abs - (span - corner_r)).hypot(a - corner_a) <= corner_r;
        }
        // U-notched gap between the lobes.
        let gap_start = plate_top + len * 0.03 + gap * 1.6;
        if l_abs < gap * 1.6 && a > gap_start - gap * 1.6 {
            let u_center = gap_start;
            if a >= u_center && l_abs < gap || (l_abs).hypot(a - u_center) < gap * 1.6 {
                return false;
            }
        }
        // A thin slit down the middle of each lobe.
        let lobe_mid = (gap + span) * 0.5;
        let slit_start = len * 0.3;
        let off = (l_abs - lobe_mid).abs();
        if a >= slit_start && off < slit || (off).hypot(a - slit_start) < slit {
            return false;
        }
        // Small notch in the end of each tine.
        let notch_r = self.mr * 0.13;
        for tine_mid in [
            (gap + lobe_mid - slit) * 0.5,
            (lobe_mid + slit + span) * 0.5,
        ] {
            if (l_abs - tine_mid).hypot(a - len) < notch_r {
                return false;
            }
        }
        true
    }

    fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.tip.0, y - self.tip.1);
        let a = dx * self.back.0 + dy * self.back.1;
        let l = dx * self.across.0 + dy * self.across.1;
        (a, l - self.wave(a))
    }

    /// Points around the tail's outer edge, for fitting it on the canvas.
    fn outline_points(&self) -> Vec<(f64, f64)> {
        let span = self.mr * 1.25 + self.mr * 0.3;
        [0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .flat_map(|&t| {
                let a = self.len * t;
                [-span, span].map(|l| {
                    (
                        self.tip.0 + self.back.0 * a + self.across.0 * l,
                        self.tip.1 + self.back.1 * a + self.across.1 * l,
                    )
                })
            })
            .collect()
    }
}

/// Paint the tail in the body's colors, replacing the thin tail stock behind its root.
/// The four ribbons fade from the body color toward `inner` (middle two) and `outer` (outer two).
fn paint_fork_tail(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    tail: &ForkTail,
    ramp: &ShadeRamp,
    inner: &ShadeRamp,
    outer: &ShadeRamp,
) {
    let lobe_mid = (tail.mr * 0.2 + tail.mr * 1.25) * 0.5;
    for py in 1..h - 1 {
        for px in 1..w - 1 {
            let idx = (py * w + px) as usize;
            let (x, y) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            let (a, l) = tail.local(x, y);
            if a < 0.0 || a > tail.len {
                continue;
            }
            if tail.contains_local(a, l) {
                let shade = 0.46 - 0.2 * (a / tail.len) - 0.08 * (l / (tail.mr * 1.25)).abs();
                let to = if l.abs() < lobe_mid { inner } else { outer };
                // Fade in quarter steps so the GIF palette stays small.
                let fade = (((a / tail.len - 0.2) / 0.7).clamp(0.0, 1.0) * 4.0).round() / 4.0;
                let ramp = blend_ramps(*ramp, *to, fade);
                rgba_pixels[idx] = choose_shade(&ramp, shade + 0.25 * fade, px, py);
            } else if a < tail.len * 0.5 && (l + tail.wave(a)).abs() < tail.mr * 0.7 {
                rgba_pixels[idx] = [0; 4];
            }
        }
    }
}

/// Normalized distance inside the top-view snout: 1 on its edge. Behind `center` it is an
/// ellipse; ahead of it the sides run straight in to a point `front_len` ahead.
fn snout_nd(fwd: f64, lat: f64, center: f64, front_len: f64, back_len: f64, half_w: f64) -> f64 {
    let f = fwd - center;
    if f <= 0.0 {
        (f / back_len).hypot(lat / half_w)
    } else {
        lat / half_w + f / front_len
    }
}

/// One of the back fins: a small shark-style dorsal fin standing up on the whale's back, leaning
/// out to one side, with a curved leading edge sweeping back to a pointed tip and a concave notch
/// in the trailing edge.
struct SharkFin {
    root: (f64, f64),
    /// Unit vector toward the head along the body.
    fwd: (f64, f64),
    /// Unit vector out from the body on this fin's side.
    out: (f64, f64),
    /// Half the root's length along the body.
    half_root: f64,
    /// How far the tip reaches out, and how far behind the root's middle it sits.
    reach: f64,
    tip_back: f64,
}

/// A front fin, drawn from a sketch: a narrow stalk opening into a round paddle with four rounded
/// white fingers on its outer rim. It reaches out from the body, sweeping back.
struct PaddleFin {
    root: (f64, f64),
    /// Unit vector toward the head along the body.
    fwd: (f64, f64),
    /// Unit vector out from the body on this fin's side.
    out: (f64, f64),
    reach: f64,
    root_half: f64,
    end_half: f64,
    /// How far behind the root the fin's center line is at the end of its reach.
    sweep: f64,
}

/// The front pair, rooted a third of the way back, flapping with the swim.
fn paddle_fins(g: &TopScene, frame_index: u32) -> [PaddleFin; 2] {
    let phase = (f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT)) * TAU;
    let (x, y, r, _, _, tx, ty, _) = spine_frame_at(&g.spine, 0.35);
    // The paddle is a little wider than the body at its widest, and the whole fin scales with
    // it: in `hit` the paddle's radius is 0.3 of the reach.
    let mid_r = spine_frame_at(&g.spine, 0.42).2;
    let end_half = mid_r * 1.1;
    // The spine runs head to tail, so its tangent points back.
    let fwd = (-tx, -ty);
    [-1.0_f64, 1.0].map(|side| {
        let out = (-ty * side, tx * side);
        let beat = (phase - side * 0.32).sin();
        PaddleFin {
            root: (x + out.0 * r * 0.7, y + out.1 * r * 0.7),
            fwd,
            out,
            reach: end_half / 0.3,
            root_half: g.mr * 0.28,
            end_half,
            sweep: g.mr * (0.75 + 0.3 * beat),
        }
    })
}

impl PaddleFin {
    fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.root.0, y - self.root.1);
        (
            dx * self.fwd.0 + dy * self.fwd.1,
            dx * self.out.0 + dy * self.out.1,
        )
    }

    /// The fin's center line along the body at distance `o` out, sweeping back.
    fn center(&self, o: f64) -> f64 {
        -self.sweep * (o / self.reach).clamp(0.0, 1.0).powf(1.3)
    }

    /// Whether a point is inside, and if so whether it is on a finger. The fin is a narrow
    /// stalk opening into a round paddle; four rounded fingers stand on the paddle's outer rim.
    fn hit(&self, x: f64, y: f64) -> Option<bool> {
        let (along, o) = self.local(x, y);
        if o < 0.0 || o > self.reach {
            return None;
        }
        let lat = along - self.center(o);
        let disc_o = self.reach * 0.55;
        let disc_r = self.reach * 0.3;
        let disc_half = self.end_half;
        let in_disc = ((o - disc_o) / disc_r).hypot(lat / disc_half) <= 1.0;
        // The stalk widens gradually toward the paddle, a gentle slope off the body.
        let flare = (o / disc_o).clamp(0.0, 1.0);
        let in_stalk = o <= disc_o
            && lat.abs() <= self.root_half + (disc_half * 0.75 - self.root_half) * flare;
        let v = lat / disc_half;
        if v.abs() < 0.97 {
            let rim = disc_o + disc_r * (1.0 - v * v).sqrt();
            // Four rounded fingers across the rim, each a half-ellipse.
            let lobe = ((v + 1.0) * 2.0).fract() * 2.0 - 1.0;
            let hump = (1.0 - lobe * lobe).max(0.0).sqrt();
            let finger_len = self.reach - disc_o - disc_r;
            if self.finger_gap(o, lat) {
                return Some(false);
            }
            if hump > 0.3 && o > rim - disc_r * 0.15 * hump && o <= rim + finger_len * hump {
                return Some(true);
            }
        }
        (in_disc || in_stalk).then_some(false)
    }

    /// Whether a point of the fin is on its Tron disc: a ring round the paddle's middle, a dot at
    /// the center, and a line down the stalk into the ring, one pixel wide.
    fn on_tron(&self, x: f64, y: f64) -> bool {
        const HALF_PX: f64 = 0.55;
        let (along, o) = self.local(x, y);
        let lat = along - self.center(o);
        let (disc_o, disc_r, disc_half) = (self.reach * 0.55, self.reach * 0.3, self.end_half);
        let rho = ((o - disc_o) / disc_r).hypot(lat / disc_half);
        let px_per_rho = disc_r.min(disc_half);
        let ring = (rho - 0.6).abs() * px_per_rho < HALF_PX;
        let dot = rho * px_per_rho < 1.2;
        let stalk = o < disc_o - disc_r * 0.6 && lat.abs() < HALF_PX;
        ring || dot || stalk || self.finger_gap(o, lat)
    }

    /// Whether a point is on a one-pixel line between two fingers, from the rim halfway out.
    fn finger_gap(&self, o: f64, lat: f64) -> bool {
        let (disc_o, disc_r, disc_half) = (self.reach * 0.55, self.reach * 0.3, self.end_half);
        let v = lat / disc_half;
        let rim = disc_o + disc_r * (1.0 - v * v).max(0.0).sqrt();
        let finger_len = self.reach - disc_o - disc_r;
        [-0.5, 0.0, 0.5]
            .iter()
            .any(|b| (v - b).abs() * disc_half < 0.55)
            && o > rim - disc_r * 0.15
            && o <= rim + finger_len * 0.55
    }

    fn outline_points(&self) -> Vec<(f64, f64)> {
        [0.0, 0.5, 1.0]
            .iter()
            .flat_map(|&s| {
                let o = self.reach * s;
                let c = self.center(o);
                [c - self.end_half, c + self.end_half].map(|along| {
                    (
                        self.root.0 + self.fwd.0 * along + self.out.0 * o,
                        self.root.1 + self.fwd.1 * along + self.out.1 * o,
                    )
                })
            })
            .collect()
    }
}

/// Paint a front fin behind the body: body-colored, white fingers.
fn paint_paddle_fin(
    rgba_pixels: &mut [[u8; 4]],
    w: u32,
    h: u32,
    fin: &PaddleFin,
    ramp: &ShadeRamp,
    fingers: &ShadeRamp,
    tron: [u8; 4],
) {
    for py in 1..h - 1 {
        for px in 1..w - 1 {
            let idx = (py * w + px) as usize;
            if rgba_pixels[idx][3] != 0 {
                continue;
            }
            if let Some(on_finger) = fin.hit(f64::from(px) + 0.5, f64::from(py) + 0.5) {
                rgba_pixels[idx] = if on_finger {
                    choose_shade(fingers, 0.9, px, py)
                } else if fin.on_tron(f64::from(px) + 0.5, f64::from(py) + 0.5) {
                    tron
                } else {
                    choose_shade(ramp, 0.4, px, py)
                };
            }
        }
    }
}

/// A pair of dorsal fins on the upper shoulders of the back, mirrored, each angled about 40
/// degrees out from upright (seen from the front, like ears on a dome). From above each shows
/// rooted partway out from the centerline, leaning outward, shortened by its tilt, swaying
/// gently with the swim.
fn shark_fins(g: &TopScene, frame_index: u32) -> [SharkFin; 2] {
    let phase = (f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT)) * TAU;
    let (x, y, r, _, _, tx, ty, _) = spine_frame_at(&g.spine, 0.53);
    // The spine runs head to tail, so its tangent points back.
    let fwd = (-tx, -ty);
    let tilt_out = 40.0_f64.to_radians().sin();
    [-1.0_f64, 1.0].map(|side| {
        let out = (-ty * side, tx * side);
        let sway = 1.0 + 0.15 * (phase - 1.2 - side * 0.4).sin();
        SharkFin {
            root: (x + out.0 * r * 0.5, y + out.1 * r * 0.5),
            fwd,
            out,
            half_root: g.mr * 0.36,
            reach: g.mr * 0.85 * tilt_out * sway,
            tip_back: g.mr * 0.45,
        }
    })
}

impl SharkFin {
    /// Along-body positions of the leading and trailing edges at share `s` of the reach.
    fn edges(&self, s: f64) -> (f64, f64) {
        let lead = self.half_root - (self.half_root + self.tip_back) * s.powf(1.6);
        let trail = -self.half_root
            + (self.half_root - self.tip_back) * s
            + self.half_root * 0.55 * (PI * s).sin();
        (lead, trail)
    }

    fn local(&self, x: f64, y: f64) -> (f64, f64) {
        let (dx, dy) = (x - self.root.0, y - self.root.1);
        (
            dx * self.fwd.0 + dy * self.fwd.1,
            dx * self.out.0 + dy * self.out.1,
        )
    }

    fn outline_points(&self) -> Vec<(f64, f64)> {
        [0.0, 0.5, 1.0]
            .iter()
            .flat_map(|&s| {
                let (lead, trail) = self.edges(s);
                [lead, trail].map(|along| {
                    let o = self.reach * s;
                    (
                        self.root.0 + self.fwd.0 * along + self.out.0 * o,
                        self.root.1 + self.fwd.1 * along + self.out.1 * o,
                    )
                })
            })
            .collect()
    }
}

/// Paint a back fin on top of the body: a shadow on the body beside it, then the fin, pale, with a pale rim along the leading edge, so it reads as standing up.
fn paint_shark_fin(rgba_pixels: &mut [[u8; 4]], w: u32, h: u32, fin: &SharkFin, rim: &ShadeRamp) {
    let inside = |x: f64, y: f64| {
        let (along, o) = fin.local(x, y);
        if o < 0.0 || o > fin.reach {
            return None;
        }
        let (lead, trail) = fin.edges(o / fin.reach);
        (along <= lead && along >= trail).then_some((lead - along, o))
    };
    // The shadow falls toward the tail and outward, as if lit from the head.
    let shadow = (
        (-fin.fwd.0 + fin.out.0) * 3.0,
        (-fin.fwd.1 + fin.out.1) * 3.0,
    );
    for py in 1..h - 1 {
        for px in 1..w - 1 {
            let idx = (py * w + px) as usize;
            let (x, y) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            if let Some((to_lead, o)) = inside(x, y) {
                rgba_pixels[idx] = if to_lead < 1.6 {
                    choose_shade(rim, 0.9, px, py)
                } else {
                    choose_shade(rim, 0.55 - 0.25 * (o / fin.reach), px, py)
                };
            } else if rgba_pixels[idx][3] != 0 && inside(x - shadow.0, y - shadow.1).is_some() {
                rgba_pixels[idx] = OUTLINE_COLOR;
            }
        }
    }
}

fn build_top_scene(bio: &TulkunBiology, frame_index: u32, sc: f64) -> TopScene {
    let phase = (f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT)) * TAU;
    let bl = bio.body_len * sc;
    let mr = bio.max_radius * sc;
    let mut spine = Vec::with_capacity(39);
    for i in 0..=38 {
        let u = i as f64 / 38.0;
        // A shorter body than the other views, a touch slimmer through the middle.
        // The head's front (u below 0.14) is drawn compressed, for a short snout.
        let u_pos = if u < 0.14 {
            0.14 - (0.14 - u) * 0.55
        } else {
            u
        };
        let x = (0.46 - u_pos) * bl * TOP_BODY_SHARE;
        let y = (u * 4.4 - phase).sin() * mr * (0.28 + 0.64 * smooth_band(0.02, 0.92, u));
        let girth = 1.0 - 0.14 * (-((u - 0.42) / 0.18).powi(2)).exp();
        // Narrow the head's front to a point.
        let taper = 0.15 + 0.85 * smooth_band(0.0, 0.26, u).sqrt();
        spine.push(pt_node(
            x,
            y,
            top_body_profile(u, bio, mr) * girth * taper,
            u,
        ));
    }

    let p0 = spine[0];
    let p3 = spine[3];
    let fx = p0.x - p3.x;
    let fy = p0.y - p3.y;
    let fl = fx.hypot(fy).max(1.0);
    let htx = fx / fl;
    let hty = fy / fl;
    let hnx = -hty;
    let hny = htx;
    let crest_flare = bio.female_phase.max(bio.bull_phase);
    let half_w = mr * (1.38 + 0.22 * bio.bull_phase) * crest_flare;
    let nose_r = mr * lerp(0.46, 0.44, bio.maturity);

    let mut hull_pts = vec![pt_node(
        p0.x + htx * (nose_r * 1.15),
        p0.y + hty * (nose_r * 1.15),
        1.5,
        0.0,
    )];
    if crest_flare > 0.15 {
        let fo = mr * 0.20 - half_w * 0.28;
        for s in [-1.0, 1.0] {
            hull_pts.push(pt_node(
                p0.x + htx * fo + hnx * half_w * s,
                p0.y + hty * fo + hny * half_w * s,
                1.5,
                0.0,
            ));
            hull_pts.push(pt_node(
                p0.x - htx * mr * 0.85 + hnx * half_w * 0.9 * s,
                p0.y - hty * mr * 0.85 + hny * half_w * 0.9 * s,
                1.5,
                0.0,
            ));
        }
    }

    let mut spike_chains = Vec::new();
    let mut aux_paddles = Vec::new();
    // No side whips in the top view.
    let kuru_whips = Vec::new();

    for side in [-1.0_f64, 1.0_f64] {
        if bio.maturity > 0.35 {
            let sp_scale = smooth_band(0.35, 0.85, bio.maturity);
            for (u_a, len_f, lat_w, back_w) in [
                (0.135, 1.05 * sp_scale, 0.72, 0.68),
                (0.225, 1.10 * sp_scale, 0.76, 0.62),
            ] {
                let (fx0, fy0, fr0, _, _, ftx, fty, fnx) = spine_frame_at(&spine, u_a);
                let fny = ftx;
                let bx = fx0 + fnx * side * (fr0 * 0.68);
                let by = fy0 + fny * side * (fr0 * 0.68);
                let ox = fnx * side * lat_w + ftx * back_w;
                let oy = fny * side * lat_w + fty * back_w;
                let ol = ox.hypot(oy).max(1.0);
                let dx = ox / ol;
                let dy = oy / ol;
                let sp_len = mr * len_f;
                let mut pts = Vec::with_capacity(7);
                for k in 0..=6 {
                    let t = k as f64 / 6.0;
                    pts.push(pt_node(
                        bx + dx * sp_len * t + ftx * (t * t * mr * 0.12),
                        by + dy * sp_len * t + fty * (t * t * mr * 0.12),
                        (mr * 0.22 * sp_scale * (1.0 - t).powf(1.25)).max(0.26),
                        t,
                    ));
                }
                spike_chains.push(pts);
            }
        } else {
            let (fx0, fy0, fr0, _, _, ftx, fty, fnx) = spine_frame_at(&spine, 0.20);
            let fny = ftx;
            let op_len = mr * 1.15;
            let mut pts = Vec::with_capacity(6);
            for k in 0..=5 {
                let t = k as f64 / 5.0;
                pts.push(pt_node(
                    fx0 + fnx * side * (fr0 * 0.55 + op_len * t * 0.72) + ftx * (op_len * t * 0.65),
                    fy0 + fny * side * (fr0 * 0.55 + op_len * t * 0.72) + fty * (op_len * t * 0.65),
                    (mr * 0.26 * (t.powf(0.65) * PI * 0.92).sin()).max(0.35),
                    t,
                ));
            }
            aux_paddles.push(pts);
        }
    }

    TopScene {
        spine,
        hx: p0.x,
        hy: p0.y,
        htx,
        hty,
        hnx,
        hny,
        mr,
        half_w,
        nose_r,
        crest_flare,
        hull_pts,
        spike_chains,
        aux_paddles,
        kuru_whips,
    }
}

/// The top-view whale for one frame, swimming koi-style: bent along a clockwise lap of the pond,
/// or hovering in place, as the day's behavior decides (see `crate::swim`).
fn render_top_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    frame_index: u32,
) -> TulkunFrame {
    let (w, h) = CameraView::Top.dimensions();
    let frame = frame_index % TOP_LOOP_FRAME_COUNT;
    let swim = swim_at(select_behavior(snapshot), frame, TOP_LOOP_FRAME_COUNT);
    let (sw, sh) = TOP_SPRITE_SIZE;
    let sprite = render_top_sprite(snapshot, coat, frame * swim.wave_speed, sw, sh);
    // The sprite's whale faces right, centered where render_top_sprite fits it.
    let (scx, scy) = (f64::from(sw) * 0.5, 10.0 + (f64::from(sh) - 34.0) * 0.5);
    let center = f64::from(TOP_POND_PIXELS) * 0.5;

    let mut rgba_pixels = vec![[0_u8; 4]; (w * h) as usize];
    for py in 0..TOP_POND_PIXELS {
        for px in 0..w {
            let (x, y) = (f64::from(px) + 0.5, f64::from(py) + 0.5);
            let (sx, sy) = match swim.course {
                // The whale's middle rides the lap, facing along it, and its body curves gently
                // toward the pond's center around a wider virtual circle, so wide fins keep
                // their shape on both sides of the turn.
                Course::Lap { angle_radians } => {
                    let (sin, cos) = angle_radians.sin_cos();
                    let (mx, my) = (center + TOP_LAP_RADIUS * cos, center + TOP_LAP_RADIUS * sin);
                    let (rx, ry) = (x - mx, y - my);
                    let along = rx * -sin + ry * cos;
                    let inward = -(rx * cos + ry * sin);
                    let bend_r = TOP_LAP_RADIUS * 1.6;
                    let from_bend = along.hypot(bend_r - inward);
                    (
                        scx + bend_r * along.atan2(bend_r - inward),
                        scy + (bend_r - from_bend),
                    )
                }
                Course::Hover {
                    heading_radians,
                    drift_pixels,
                } => {
                    let (dx, dy) = (x - center - drift_pixels[0], y - center - drift_pixels[1]);
                    let (sin, cos) = heading_radians.sin_cos();
                    (scx + cos * dx + sin * dy, scy - sin * dx + cos * dy)
                }
            };
            if sx < 0.0 || sy < 0.0 || sx >= f64::from(sw) || sy >= f64::from(sh) {
                continue;
            }
            let [r, g, b, a] = sprite.rgba_pixels[(sy as u32 * sw + sx as u32) as usize];
            if a == 0 {
                continue;
            }
            let k = swim.depth * 0.7;
            let tint = |c: u8, d: u8| (f64::from(c) * (1.0 - k) + f64::from(d) * k).round() as u8;
            rgba_pixels[(py * w + px) as usize] = [
                tint(r, DEEP_WATER[0]),
                tint(g, DEEP_WATER[1]),
                tint(b, DEEP_WATER[2]),
                255,
            ];
        }
    }

    if let (
        Some(phase),
        Course::Hover {
            heading_radians,
            drift_pixels,
        },
    ) = (swim.feeding_phase, swim.course)
    {
        // Two rings spreading from just ahead of the snout, fading out as they widen.
        let ahead = f64::from(sw) * 0.5;
        let (hx, hy) = (
            center + drift_pixels[0] + heading_radians.cos() * ahead,
            center + drift_pixels[1] + heading_radians.sin() * ahead,
        );
        for ring_phase in [phase, (phase + 0.5).fract()] {
            if ring_phase > 0.85 {
                continue;
            }
            let radius = 3.0 + ring_phase * 18.0;
            let color = coat.cream[3 - (ring_phase * 3.5) as usize];
            for py in 0..TOP_POND_PIXELS {
                for px in 0..w {
                    let d = (f64::from(px) + 0.5 - hx).hypot(f64::from(py) + 0.5 - hy);
                    let idx = (py * w + px) as usize;
                    if (d - radius).abs() < 0.6 && rgba_pixels[idx][3] == 0 {
                        rgba_pixels[idx] = color;
                    }
                }
            }
        }
    }

    TulkunFrame {
        width: w,
        height: h,
        rgba_pixels,
    }
}

/// The top-view whale facing right on a `w` by `h` canvas, fit inside it.
fn render_top_sprite(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    frame_index: u32,
    w: u32,
    h: u32,
) -> TulkunFrame {
    let effective_commits = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let bio = TulkunBiology::from_commits(effective_commits);
    let top = TopCoat::new(snapshot, coat);
    let coat = &top.as_coat();

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut expand = |x: f64, y: f64, r: f64| {
        min_x = min_x.min(x - r);
        max_x = max_x.max(x + r);
        min_y = min_y.min(y - r);
        max_y = max_y.max(y + r);
    };

    for s in 0..8 {
        let f_idx = ((s as f64 * f64::from(LOOP_FRAME_COUNT)) / 8.0).round() as u32;
        let g0 = build_top_scene(&bio, f_idx, 1.0);
        for p in &g0.spine {
            expand(p.x, p.y, p.r);
        }
        for p in &g0.hull_pts {
            expand(p.x, p.y, p.r);
        }
        for sc in &g0.spike_chains {
            for p in sc {
                expand(p.x, p.y, p.r);
            }
        }
        for ap in &g0.aux_paddles {
            for p in ap {
                expand(p.x, p.y, p.r);
            }
        }
        for fin in paddle_fins(&g0, f_idx) {
            for (x, y) in fin.outline_points() {
                expand(x, y, 1.0);
            }
        }
        for (x, y) in fork_tail(&g0, f_idx).outline_points() {
            expand(x, y, 1.0);
        }
        for fin in shark_fins(&g0, f_idx) {
            for (x, y) in fin.outline_points() {
                expand(x, y, 1.0);
            }
        }
    }

    let fit_scale = ((f64::from(w) - 28.0) / (max_x - min_x).max(1.0))
        .min((f64::from(h) - 34.0) / (max_y - min_y).max(1.0))
        .min(1.05);
    let mut g = build_top_scene(&bio, frame_index, fit_scale);
    let off_x = f64::from(w) * 0.5 - (min_x + max_x) * 0.5 * fit_scale;
    let off_y = 10.0 + (f64::from(h) - 34.0) * 0.5 - (min_y + max_y) * 0.5 * fit_scale;

    for p in &mut g.spine {
        p.x += off_x;
        p.y += off_y;
    }
    g.hx += off_x;
    g.hy += off_y;
    for sc in &mut g.spike_chains {
        for p in sc {
            p.x += off_x;
            p.y += off_y;
        }
    }
    for ap in &mut g.aux_paddles {
        for p in ap {
            p.x += off_x;
            p.y += off_y;
        }
    }
    for kw in &mut g.kuru_whips {
        for p in kw {
            p.x += off_x;
            p.y += off_y;
        }
    }

    let mut rgba_pixels = vec![[0_u8; 4]; (w * h) as usize];
    let is_calf = bio.maturity < 0.36;

    for py in 2..(h - 20) {
        for px in 2..(w - 2) {
            let sx = f64::from(px) + 0.5;
            let sy = f64::from(py) + 0.5;
            let p_idx = (py * w + px) as usize;

            // 1. Dorsal sensory crest shield & rounded snout
            let dx = sx - g.hx;
            let dy = sy - g.hy;
            let fwd = dx * g.htx + dy * g.hty;
            let lat = (dx * g.hnx + dy * g.hny).abs();
            let mut head_col = None;

            if g.crest_flare <= 0.18 || bio.maturity < 0.35 {
                let nd = snout_nd(fwd, lat, -g.mr * 0.15, g.mr * 0.3, g.mr * 0.4, g.mr * 0.42);
                if nd <= 1.0 && fwd >= -g.mr * 0.10 {
                    let spotted = smooth_noise(fwd * 0.22 + 3.0, lat * 0.22, 41) > 0.56;
                    let ramp = if spotted { &coat.cream } else { &coat.belly };
                    head_col = Some(choose_shade(ramp, 0.45 + 0.45 * (1.0 - nd * 0.65), px, py));
                }
            } else {
                let ncf = 0.0;
                let nd = snout_nd(
                    fwd,
                    lat,
                    ncf,
                    g.nose_r * 0.24,
                    g.nose_r * 0.96,
                    g.nose_r * 0.82,
                );
                if nd <= 1.0 && fwd >= -g.mr * 0.10 {
                    let stripe = smooth_band(ncf + g.nose_r * 0.05, ncf - g.nose_r * 0.85, fwd)
                        > 0.50
                        && (lat * 3.8
                            + smooth_noise(f64::from(px) * 0.4, f64::from(py) * 0.4, 7) * 1.2)
                            .sin()
                            > 0.35;
                    head_col = Some(if stripe {
                        choose_shade(&coat.armor, 0.26, px, py)
                    } else {
                        choose_shade(&coat.cream, 0.56 + 0.42 * (1.0 - nd * 0.8), px, py)
                    });
                } else {
                    // Front edge of the shield: a short, sharp chevron.
                    let ff = g.mr * 0.12 - lat * 1.6;
                    let rf = lerp(
                        -g.mr * 0.94,
                        -g.mr * 0.70,
                        ((lat - g.mr * 0.4) / (g.half_w - g.mr * 0.4).max(1.0))
                            .clamp(0.0, 1.0)
                            .powf(0.85),
                    );
                    let obl = g.half_w - ((ff - fwd) * 0.16).clamp(0.0, g.mr * 0.14);
                    if lat <= obl && fwd <= ff && fwd >= rf {
                        let d_f = ff - fwd;
                        let d_s = obl - lat;
                        let d_r = fwd - rf;
                        let rim = 1.3_f64.max(g.mr * 0.115);
                        let cm = 1.0 - smooth_band(g.mr * 0.38, g.mr * 0.72, lat);
                        let fg = 1.0 - (d_f / (ff - rf).max(1.0)).clamp(0.0, 1.0);
                        if lat > g.nose_r * 0.55
                            && (d_f < rim || (d_s < rim * 0.75 && d_f < g.mr * 0.36))
                        {
                            head_col = Some(choose_shade(
                                &coat.cream,
                                0.70 + 0.28 * (1.0 - d_f.min(d_s) / rim),
                                px,
                                py,
                            ));
                        } else if lat > g.nose_r * 0.72
                            && d_f >= rim
                            && d_f < rim + g.mr * 0.18
                            && (lat * 3.5).sin() > 0.5
                        {
                            head_col = Some(choose_shade(&coat.armor, 0.20, px, py));
                        } else if d_r < 1.1 && lat > g.mr * 0.62 {
                            head_col = Some(choose_shade(&coat.armor, 0.18, px, py));
                        } else if cm > 0.52 {
                            head_col = Some(choose_shade(&coat.armor, 0.20 + 0.22 * fg, px, py));
                        } else {
                            let lat_b = ((lat - g.mr * 0.48) / (g.half_w - g.mr * 0.48).max(1.0))
                                .clamp(0.0, 1.0);
                            head_col = Some(choose_shade(
                                &coat.crest_core,
                                0.26 + 0.46 * lat_b + 0.20 * fg - cm * 0.22,
                                px,
                                py,
                            ));
                        }
                    }
                }
            }
            if let Some(col) = head_col {
                rgba_pixels[p_idx] = col;
                continue;
            }

            // 2. Dorsal body spine
            if let Some(b) = sample_chain(&g.spine, sx, sy) {
                let ridge = 1.0 - b.lat_frac.abs();
                if is_calf {
                    let p = smooth_noise(b.u * 9.0, b.lat_frac * 4.5, 42);
                    let mut br = 0.32 + 0.52 * ridge;
                    if b.dist > b.active_r - 1.0 && b.active_r > 2.0 {
                        br *= 0.68;
                    }
                    let spotted =
                        p > 0.57 || (b.u * 22.0 - b.lat_frac.abs() * 3.8 + p * 2.4).sin() > 0.72;
                    let ramp = if spotted { &coat.cream } else { &coat.belly };
                    rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                    continue;
                }
                let mut br = 0.16
                    + 0.42 * ridge.powf(1.35)
                    + 0.38
                        * (-((b.u - 0.41) / 0.085).powi(2)).exp()
                        * (-(b.lat_frac / 0.25).powi(2)).exp();
                let warp = smooth_noise(b.u * 7.5, b.lat_frac * 4.5, 21) * 0.75;
                let is_web = b.u > 0.28
                    && b.u < 0.82
                    && ((b.u * 23.0 - b.lat_frac.abs() * 4.2 + warp).sin().abs() < 0.085
                        || (b.u * 15.0 + b.lat_frac.abs() * 3.1 - warp).cos().abs() < 0.07)
                    && b.lat_frac.abs() > 0.15;
                let nf = smooth_noise(b.u * 3.8, b.lat_frac * 22.0, 9);
                let streak = b.u > 0.12
                    && b.u < 0.32
                    && b.lat_frac.abs() < 0.34
                    && (nf * (((b.u - 0.12) / 0.2).clamp(0.0, 1.0) * PI).sin()) > 0.48;
                let mut ramp = &coat.armor;
                // Orca-style patches: an oval behind each eye and a swept saddle behind the
                // dorsal fins.
                let side = b.lat_frac.abs();
                let eye = ((b.u - 0.22) / 0.06).hypot((side - 0.55) / 0.2) <= 1.0;
                let saddle = ((b.u - 0.64 - 0.1 * side) / 0.065).hypot(b.lat_frac / 0.85) <= 1.0;
                if eye || saddle {
                    let patch = if eye { &top.orca_eye } else { &top.orca_saddle };
                    rgba_pixels[p_idx] = choose_shade(patch, 0.45 + 0.4 * ridge, px, py);
                    continue;
                }
                if tron_circuit(b.u, b.lat_frac, b.active_r) {
                    rgba_pixels[p_idx] = top.tron[3];
                    continue;
                }
                if b.u < 0.11 {
                    br *= 0.8;
                } else if streak {
                    ramp = &coat.belly;
                    br = 0.30 + 0.52 * ((nf - 0.45) * 2.2).clamp(0.0, 1.0) * ridge;
                } else if is_web {
                    br = (br + 0.36).min(0.84);
                }
                if b.dist > b.active_r - 1.1 && b.active_r > 2.2 {
                    br *= 0.65;
                }
                rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                continue;
            }

            let mut painted = false;
            // 4. Calf opercular paddles, adult dorsal spikes, kuru whips
            for ap in &g.aux_paddles {
                if let Some(h_hit) = sample_chain(ap, sx, sy) {
                    let ramp = if h_hit.u > 0.45 {
                        &coat.cream
                    } else {
                        &coat.belly
                    };
                    rgba_pixels[p_idx] =
                        choose_shade(ramp, 0.40 + 0.42 * (1.0 - h_hit.lat_frac.abs()), px, py);
                    painted = true;
                    break;
                }
            }
            if painted {
                continue;
            }

            for sc in &g.spike_chains {
                if let Some(h_hit) = sample_chain(sc, sx, sy) {
                    let br = 0.22 + 0.36 * (1.0 - h_hit.lat_frac.abs()) * (1.0 - h_hit.u * 0.35);
                    rgba_pixels[p_idx] = choose_shade(&coat.armor, br, px, py);
                    painted = true;
                    break;
                }
            }
            if painted {
                continue;
            }

            for kw in &g.kuru_whips {
                if sample_chain(kw, sx, sy).is_some() {
                    rgba_pixels[p_idx] = choose_shade(&coat.armor, 0.25, px, py);
                    painted = true;
                    break;
                }
            }
            if painted {
                continue;
            }
        }
    }

    let tail_ramp = if is_calf { &coat.belly } else { &coat.armor };
    for fin in paddle_fins(&g, frame_index) {
        paint_paddle_fin(
            &mut rgba_pixels,
            w,
            h,
            &fin,
            tail_ramp,
            &coat.cream,
            top.tron[3],
        );
    }
    for fin in shark_fins(&g, frame_index) {
        paint_shark_fin(&mut rgba_pixels, w, h, &fin, &coat.cream);
    }
    paint_tron_lines(&mut rgba_pixels, w, h, &top);
    paint_fork_tail(
        &mut rgba_pixels,
        w,
        h,
        &fork_tail(&g, frame_index),
        tail_ramp,
        &top.orca_eye,
        &top.orca_saddle,
    );
    edge_tron_lines(&mut rgba_pixels, w, h, &top);
    apply_pixel_outline(&mut rgba_pixels, w, h);

    TulkunFrame {
        width: w,
        height: h,
        rgba_pixels,
    }
}

/// Whether a body point is on the Tron-style line down the middle of the back, one pixel wide.
/// `u` runs head to tail and `lat_frac` across the body; `radius` turns it into pixels.
fn tron_circuit(u: f64, lat_frac: f64, radius: f64) -> bool {
    (0.14..0.5).contains(&u) && lat_frac.abs() * radius < 0.55
}

/// Darken base pixels beside a Tron line to the base's deepest shade, so the line stands out.
fn edge_tron_lines(rgba_pixels: &mut [[u8; 4]], w: u32, h: u32, top: &TopCoat) {
    let src = rgba_pixels.to_vec();
    let line = top.tron[3];
    for py in 1..h - 1 {
        for px in 1..w - 1 {
            let idx = (py * w + px) as usize;
            if top.base.contains(&src[idx])
                && [idx - 1, idx + 1, idx - w as usize, idx + w as usize]
                    .iter()
                    .any(|&n| src[n] == line)
            {
                rgba_pixels[idx] = top.base[0];
            }
        }
    }
}

/// Glowing lines wherever the body meets a pale part: every other painted pixel touching one.
fn paint_tron_lines(rgba_pixels: &mut [[u8; 4]], w: u32, h: u32, top: &TopCoat) {
    let pale = |p: [u8; 4]| top.pale.contains(&p);
    let src = rgba_pixels.to_vec();
    for py in 1..h - 1 {
        for px in 1..w - 1 {
            let idx = (py * w + px) as usize;
            if src[idx][3] == 0 || pale(src[idx]) {
                continue;
            }
            let touches = [idx - 1, idx + 1, idx - w as usize, idx + w as usize]
                .iter()
                .any(|&n| pale(src[n]));
            if touches {
                rgba_pixels[idx] = top.tron[3];
            }
        }
    }
    // Piping traced a few pixels inside the silhouette, over body, fins and tail alike.
    const INSET: u32 = 3;
    let n = (w * h) as usize;
    let mut dist = vec![u32::MAX; n];
    let mut queue = std::collections::VecDeque::new();
    for (i, p) in src.iter().enumerate() {
        if p[3] == 0 {
            dist[i] = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx < w && ny < h {
                let j = (ny * w + nx) as usize;
                if dist[j] == u32::MAX {
                    dist[j] = dist[i] + 1;
                    queue.push_back(j);
                }
            }
        }
    }
    for i in 0..n {
        if dist[i] == INSET && top.base.contains(&src[i]) {
            rgba_pixels[i] = top.tron[3];
        }
    }
}

struct DiveScene {
    spine: Vec<SpineNode>,
    near_wing: CurvedBlade,
    far_wing: CurvedBlade,
    op_fin: CurvedBlade,
    tail_blades: Vec<CurvedBlade>,
    kuru_pts: Vec<SpineNode>,
    pelvic_pts: Vec<SpineNode>,
    crest_blade: Option<CurvedBlade>,
}

fn build_dive_scene(bio: &TulkunBiology, frame_index: u32, sc: f64) -> DiveScene {
    let phase = (f64::from(frame_index % LOOP_FRAME_COUNT) / f64::from(LOOP_FRAME_COUNT)) * TAU;
    let bl = bio.body_len * sc;
    let mr = bio.max_radius * sc;
    let stub = ((bio.fin_stubbiness - 0.52) / 0.64).clamp(0.0, 1.0);
    let heave = phase.sin() * mr * 0.16;

    // Smooth 3/4 diving arch from upper-left tail stock toward lower-right plunging head
    let p0 = (bl * 0.44, mr * 0.82 + heave * 0.5);
    let p1 = (bl * 0.16, -mr * 0.42 + heave * 0.8);
    let p2 = (-bl * 0.18, -mr * 0.86 + heave * 0.4);
    let p3 = (-bl * 0.46, -mr * 0.18 - phase.cos() * mr * 0.34);

    let mut spine = Vec::with_capacity(39);
    for i in 0..=38 {
        let u = i as f64 / 38.0;
        let (x, y) = cubic_bezier_2d(p0, p1, p2, p3, u);
        let wave = (u * PI * 2.1 - phase).sin() * mr * 0.20 * u.powf(1.2);
        let (rt, rb) = if u < 0.24 {
            let hu = u / 0.24;
            let base_t = mr * lerp(0.38, 0.92, hu.powf(0.55));
            let calf_bump = (hu * PI).sin() * (mr * 0.16);
            let fem_wedge = (1.0 - hu).max(0.0).powf(1.2)
                * ((hu * 4.0).min(1.0) * FRAC_PI_2).sin()
                * (mr * 0.65);
            let bull_crest = if hu < 0.45 {
                ((hu / 0.45) * FRAC_PI_2).sin() * (mr * 1.35)
            } else {
                (((1.0 - hu) / 0.55).max(0.0)).powf(1.6) * (mr * 0.75)
            };
            let crest = calf_bump * (1.0 - bio.female_phase)
                + fem_wedge * bio.female_phase * (1.0 - bio.bull_phase * 0.4)
                + bull_crest * bio.bull_phase;
            let bot = mr * lerp(0.32, 0.96, ((hu * 1.3).min(1.0) * FRAC_PI_2).sin());
            (base_t + crest, bot)
        } else if u < 0.64 {
            let env = (((u - 0.24) / 0.40) * PI * 0.44).cos();
            (mr * 0.96 * env, mr * 1.02 * env)
        } else {
            let taper = lerp(0.54, 0.15, ((u - 0.64) / 0.36).powf(0.85));
            (mr * taper, mr * taper)
        };
        spine.push(SpineNode {
            x,
            y: y + wave,
            r_top: rt.max(1.0),
            r_bot: rb.max(1.0),
            r: (rt + rb) * 0.5,
            u,
        });
    }

    // Head crest is built directly into the Side-style head silhouette (no separate crest_blade)
    let crest_blade: Option<CurvedBlade> = None;

    // Foreground sweeping pectoral scythe-wing (broad curved blade sweeping down-left)
    let (mx, my, _, _, mrb, mtx, mty, mnx) = spine_frame_at(&spine, 0.37);
    let (vnx, vny) = (-mnx, -mtx);
    let wing_len = mr * lerp(1.95, 3.65, stub);
    let flap = (phase - 0.6).sin() * mr * 0.46;
    let mw_p0 = (mx + vnx * mrb * 0.25, my + vny * mrb * 0.25);
    let mw_p1 = (
        mx + mtx * wing_len * 0.22 + vnx * (wing_len * 0.32 + flap * 0.25),
        my + mty * wing_len * 0.22 + vny * (wing_len * 0.32 + flap * 0.25),
    );
    let mw_p2 = (
        mx + mtx * wing_len * 0.64 + vnx * (wing_len * 0.64 + flap * 0.60),
        my + mty * wing_len * 0.64 + vny * (wing_len * 0.64 + flap * 0.60),
    );
    let mw_p3 = (
        mx + mtx * wing_len * 1.02 + vnx * (wing_len * 0.82 + flap * 0.88),
        my + mty * wing_len * 1.02 + vny * (wing_len * 0.82 + flap * 0.88),
    );
    let near_wing = build_curved_blade(
        mw_p0,
        mw_p1,
        mw_p2,
        mw_p3,
        |s| leaf_half_profile(s, mr * 0.26, mr * lerp(0.36, 0.50, stub), 0.34, 0.12),
        |s| leaf_half_profile(s, mr * 0.20, mr * lerp(0.28, 0.38, stub), 0.28, 0.10),
        4,
        0.5,
    );

    // Foreshortened far-side pectoral wing behind the arched torso (dorsal/far side)
    let (fx, fy, _, frt, _, ftx, fty, fnx) = spine_frame_at(&spine, 0.33);
    let fny = ftx;
    let fw_len = wing_len * 0.62;
    let far_wing = build_curved_blade(
        (fx + fnx * frt * 0.30, fy + fny * frt * 0.30),
        (
            fx + ftx * fw_len * 0.24 + fnx * (fw_len * 0.36 - flap * 0.2),
            fy + fty * fw_len * 0.24 + fny * (fw_len * 0.36 - flap * 0.2),
        ),
        (
            fx + ftx * fw_len * 0.65 + fnx * (fw_len * 0.56 - flap * 0.4),
            fy + fty * fw_len * 0.65 + fny * (fw_len * 0.56 - flap * 0.4),
        ),
        (
            fx + ftx * fw_len * 0.98 + fnx * (fw_len * 0.62 - flap * 0.5),
            fy + fty * fw_len * 0.98 + fny * (fw_len * 0.62 - flap * 0.5),
        ),
        |s| leaf_half_profile(s, mr * 0.18, mr * 0.32, 0.36, 0.12),
        |s| leaf_half_profile(s, mr * 0.16, mr * 0.26, 0.32, 0.10),
        -3,
        0.4,
    );

    // Curved opercular fin + trailing kuru neural whip (ventral side)
    let (ox, oy, _, _, orb, otx, oty, onx) = spine_frame_at(&spine, 0.24);
    let (ovx, ovy) = (-onx, -otx);
    let op_len = mr * lerp(0.95, 1.48, stub);
    let aux_flap = (phase - 0.9).cos() * mr * 0.22;
    let op_fin = build_curved_blade(
        (ox + ovx * orb * 0.32, oy + ovy * orb * 0.32),
        (
            ox + otx * op_len * 0.25 + ovx * (orb * 0.35 + op_len * 0.45 + aux_flap * 0.3),
            oy + oty * op_len * 0.25 + ovy * (orb * 0.35 + op_len * 0.45 + aux_flap * 0.3),
        ),
        (
            ox + otx * op_len * 0.58 + ovx * (orb * 0.30 + op_len * 0.80 + aux_flap * 0.7),
            oy + oty * op_len * 0.58 + ovy * (orb * 0.30 + op_len * 0.80 + aux_flap * 0.7),
        ),
        (
            ox + otx * op_len * 0.84 + ovx * (orb * 0.20 + op_len * 0.96 + aux_flap),
            oy + oty * op_len * 0.84 + ovy * (orb * 0.20 + op_len * 0.96 + aux_flap),
        ),
        |s| leaf_half_profile(s, mr * 0.16, mr * 0.26, 0.42, 0.14),
        |s| leaf_half_profile(s, mr * 0.12, mr * 0.20, 0.38, 0.12),
        3,
        0.3,
    );

    let mut kuru_pts = Vec::new();
    if bio.kuru_scale > 0.05 {
        let (kx, ky, _, _, krb, ktx, kty, knx) = spine_frame_at(&spine, 0.52);
        let (kvx, kvy) = (-knx, -ktx);
        let kp0 = (
            ox + otx * 2.0 + ovx * orb * 0.78,
            oy + oty * 2.0 + ovy * orb * 0.78,
        );
        let kp1 = (
            lerp(kp0.0, kx, 0.40) + kvx * (mr * 0.82 * bio.kuru_scale + aux_flap * 0.5),
            lerp(kp0.1, ky, 0.40) + kvy * (mr * 0.82 * bio.kuru_scale + aux_flap * 0.5),
        );
        let kp2 = (
            lerp(kp0.0, kx, 0.75) + kvx * (mr * 0.58 * bio.kuru_scale + aux_flap * 0.3),
            lerp(kp0.1, ky, 0.75) + kvy * (mr * 0.58 * bio.kuru_scale + aux_flap * 0.3),
        );
        let kp3 = (
            kx + kvx * krb * 0.82 + ktx * 2.0,
            ky + kvy * krb * 0.82 + kty * 2.0,
        );
        for k in 0..=14 {
            let t = k as f64 / 14.0;
            let (px, py) = cubic_bezier_2d(kp0, kp1, kp2, kp3, t);
            kuru_pts.push(pt_node(px, py, (mr * 0.065).max(0.75), t));
        }
    }

    let mut pelvic_pts = Vec::new();
    if bio.maturity > 0.20 {
        let (px0, py0, _, _, prb, ptx, pty, pnx) = spine_frame_at(&spine, 0.76);
        let (pvx, pvy) = (-pnx, -ptx);
        let p_len = mr * 1.05 * stub;
        for k in 0..=6 {
            let t = k as f64 / 6.0;
            pelvic_pts.push(pt_node(
                px0 + ptx * p_len * 0.55 * t + pvx * (prb * 0.5 + p_len * 0.62 * t),
                py0 + pty * p_len * 0.55 * t + pvy * (prb * 0.5 + p_len * 0.62 * t),
                (mr * 0.22 * (1.0 - t * 0.75)).max(0.60),
                t,
            ));
        }
    }

    // Broad curved caudal tail flukes trailing behind the peduncle
    let (tx, ty, _, _, _, t_dir_x, t_dir_y, _) = spine_frame_at(&spine, 0.94);
    let base_ang = t_dir_y.atan2(t_dir_x);
    let fl_whip = (phase - 2.0).cos() * 0.14;
    let mut tail_blades = Vec::with_capacity(2);
    for (idx, (a_off, curve, len_f, z)) in [
        (-0.56 + fl_whip, -0.22, 2.35, -1),
        (0.28 + fl_whip, 0.26, 2.50, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let a1 = base_ang + a_off;
        let a2 = a1 + curve;
        let flen = mr * lerp(1.65, 2.55, stub) * (len_f / 2.4);
        let d1 = (a1.cos(), a1.sin());
        let dm = (((a1 + a2) * 0.5).cos(), ((a1 + a2) * 0.5).sin());
        let d2 = (a2.cos(), a2.sin());
        tail_blades.push(build_curved_blade(
            (tx, ty),
            (tx + d1.0 * flen * 0.34, ty + d1.1 * flen * 0.34),
            (tx + dm.0 * flen * 0.70, ty + dm.1 * flen * 0.70),
            (tx + d2.0 * flen, ty + d2.1 * flen),
            |s| {
                leaf_half_profile(s, mr * 0.11, mr * lerp(0.24, 0.34, stub), 0.56, 0.24)
                    .max(if s < 0.92 { 0.65 } else { 0.40 })
            },
            |s| {
                leaf_half_profile(s, mr * 0.09, mr * lerp(0.20, 0.28, stub), 0.54, 0.24)
                    .max(if s < 0.92 { 0.62 } else { 0.40 })
            },
            z,
            idx as f64,
        ));
    }

    DiveScene {
        spine,
        near_wing,
        far_wing,
        op_fin,
        tail_blades,
        kuru_pts,
        pelvic_pts,
        crest_blade,
    }
}

fn shift_blade(blade: &mut CurvedBlade, ox: f64, oy: f64) {
    for smp in &mut blade.samples {
        smp.x += ox;
        smp.y += oy;
    }
}

fn render_dive_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    frame_index: u32,
) -> TulkunFrame {
    let w = FRAME_WIDTH_PIXELS;
    let h = FRAME_HEIGHT_PIXELS;
    let effective_commits = snapshot
        .total_contributions
        .max(snapshot.monthly_contributions);
    let bio = TulkunBiology::from_commits(effective_commits);

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut expand = |x: f64, y: f64, r: f64| {
        min_x = min_x.min(x - r);
        max_x = max_x.max(x + r);
        min_y = min_y.min(y - r);
        max_y = max_y.max(y + r);
    };

    for s in 0..8 {
        let f_idx = ((s as f64 * f64::from(LOOP_FRAME_COUNT)) / 8.0).round() as u32;
        let g0 = build_dive_scene(&bio, f_idx, 1.0);
        for p in &g0.spine {
            expand(p.x, p.y - p.r_top, 0.0);
            expand(p.x, p.y + p.r_bot, 0.0);
        }
        if let Some(cb) = &g0.crest_blade {
            for p in &cb.bbox_pts {
                expand(p.x, p.y, p.r);
            }
        }
        for p in &g0.kuru_pts {
            expand(p.x, p.y, p.r);
        }
        for p in &g0.pelvic_pts {
            expand(p.x, p.y, p.r);
        }
        for b in [&g0.near_wing, &g0.far_wing, &g0.op_fin] {
            for p in &b.bbox_pts {
                expand(p.x, p.y, p.r);
            }
        }
        for tb in &g0.tail_blades {
            for p in &tb.bbox_pts {
                expand(p.x, p.y, p.r);
            }
        }
    }

    let fit_scale = ((f64::from(w) - 26.0) / (max_x - min_x).max(1.0))
        .min((f64::from(h) - 34.0) / (max_y - min_y).max(1.0))
        .min(1.02);
    let mut g = build_dive_scene(&bio, frame_index, fit_scale);
    let off_x = f64::from(w) * 0.5 - (min_x + max_x) * 0.5 * fit_scale;
    let off_y = 8.0 + (f64::from(h) - 34.0) * 0.5 - (min_y + max_y) * 0.5 * fit_scale;

    for list in [&mut g.spine, &mut g.kuru_pts, &mut g.pelvic_pts] {
        for p in list {
            p.x += off_x;
            p.y += off_y;
        }
    }
    if let Some(cb) = &mut g.crest_blade {
        shift_blade(cb, off_x, off_y);
    }
    shift_blade(&mut g.near_wing, off_x, off_y);
    shift_blade(&mut g.far_wing, off_x, off_y);
    shift_blade(&mut g.op_fin, off_x, off_y);
    for tb in &mut g.tail_blades {
        shift_blade(tb, off_x, off_y);
    }

    let mut rgba_pixels = vec![[0_u8; 4]; (w * h) as usize];
    let is_calf = bio.maturity < 0.36;

    for py in 2..(h - 20) {
        for px in 2..(w - 2) {
            let sx = f64::from(px) + 0.5;
            let sy = f64::from(py) + 0.5;
            let p_idx = (py * w + px) as usize;

            // 1. Foreground sweeping pectoral scythe-wing
            if let Some(wh) = sample_curved_blade(&g.near_wing, sx, sy) {
                let is_trim = wh.norm_lat > 0.22 || wh.norm_lat < -0.58 || wh.s > 0.72;
                let ramp = if is_calf {
                    if is_trim {
                        &coat.cream
                    } else {
                        &coat.belly
                    }
                } else if is_trim {
                    &coat.cream
                } else {
                    &coat.armor
                };
                let mut br = if is_trim {
                    0.62 + 0.32 * (1.0 - wh.norm_lat.abs())
                } else {
                    0.22 + 0.36 * (1.0 - wh.norm_lat.abs())
                };
                if wh.edge_dist < 0.85 && !is_trim {
                    br *= 0.72;
                }
                rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                continue;
            }

            // 2. Curved opercular fin
            if let Some(oh) = sample_curved_blade(&g.op_fin, sx, sy) {
                let is_trim = oh.s > 0.52 || oh.norm_lat > 0.30;
                let ramp = if is_trim {
                    &coat.cream
                } else if is_calf {
                    &coat.belly
                } else {
                    &coat.armor
                };
                let br = if is_trim {
                    0.62 + 0.30 * oh.s
                } else {
                    0.26 + 0.32 * (1.0 - oh.norm_lat.abs())
                };
                rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                continue;
            }

            // 3. Foreground tail fluke
            let mut painted_fg_tail = false;
            for tb in g.tail_blades.iter().filter(|t| t.z > 0) {
                if let Some(th) = sample_curved_blade(tb, sx, sy) {
                    let ramp = if is_calf {
                        if th.s < 0.25 && th.norm_lat.abs() < 0.30 {
                            &coat.belly
                        } else {
                            &coat.cream
                        }
                    } else if th.s > 0.70 && th.edge_dist < 1.3 {
                        &coat.cream
                    } else {
                        &coat.armor
                    };
                    let br = if is_calf {
                        0.58 + 0.32 * (1.0 - th.norm_lat.abs())
                    } else {
                        0.22 + 0.32 * (1.0 - th.norm_lat.abs())
                    };
                    rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                    painted_fg_tail = true;
                    break;
                }
            }
            if painted_fg_tail {
                continue;
            }

            // 4. Sculpted dorsal sensory crest flange
            if let Some(cb) = &g.crest_blade {
                if let Some(ch) = sample_curved_blade(cb, sx, sy) {
                    let is_upper_ridge = ch.norm_lat > 0.44;
                    let is_lower_seam = ch.norm_lat < -0.50;
                    let (ramp, br) = if is_upper_ridge
                        && ch.s < 0.28
                        && bio.female_phase > 0.35
                        && bio.bull_phase < 0.4
                    {
                        (&coat.crest_tip, 0.60 + 0.28 * (1.0 - ch.s))
                    } else if is_upper_ridge {
                        (&coat.cream, 0.64 + 0.28 * (1.0 - ch.s * 0.4))
                    } else if is_lower_seam {
                        (&coat.armor, 0.20)
                    } else {
                        (&coat.crest_core, 0.24 + 0.40 * (1.0 - ch.norm_lat.abs()))
                    };
                    rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                    continue;
                }
            }

            // 5. Hydrodynamic 3/4 diving torso with Side-style head silhouette & crest
            if let Some(b) = sample_chain(&g.spine, sx, sy) {
                if bio.bull_phase > 0.35
                    && b.u > 0.08
                    && b.u < 0.18
                    && b.lat_frac < -0.55
                    && (b.u - 0.08) / 0.10 < 0.65 * bio.bull_phase
                {
                    continue;
                }

                let mut ramp = if is_calf { &coat.belly } else { &coat.armor };
                let mut br = 0.26 + 0.52 * (-b.lat_frac * 0.5 + 0.5).clamp(0.0, 1.0);

                if is_calf {
                    let p = smooth_noise(b.u * 9.5, b.lat_frac * 4.2, 42);
                    if b.lat_frac > 0.16
                        || (b.u > 0.03
                            && (p > 0.51 || (b.u * 19.0 - b.lat_frac * 3.5 + p * 2.2).sin() > 0.68))
                    {
                        ramp = &coat.cream;
                        br = 0.52 + 0.40 * (1.0 - b.lat_frac.abs());
                    }
                } else {
                    let is_ventral = b.lat_frac > 0.14;
                    if is_ventral {
                        if b.u < 0.34 && (b.lat_frac > 0.32 || b.u < 0.20) {
                            ramp = &coat.cream;
                            br = 0.58 + 0.28 * (1.0 - b.lat_frac * 0.5);
                        } else {
                            ramp = &coat.belly;
                            br = 0.42 + 0.32 * (1.0 - b.lat_frac * 0.4);
                        }
                    }
                    if b.u < 0.18 && b.lat_frac < -0.38 {
                        ramp = if bio.female_phase > 0.3 && bio.bull_phase < 0.4 && b.u < 0.04 {
                            &coat.crest_tip
                        } else {
                            &coat.crest_core
                        };
                    }
                    if b.u > 0.03 && b.u < 0.22 && b.lat_frac > -0.15 && b.lat_frac < 0.68 {
                        let tooth = ((b.u - 0.03) * bio.jaw_tooth_count * 32.0).sin();
                        if b.lat_frac <= 0.15 + tooth.max(0.0) * 0.32 {
                            ramp = &coat.armor;
                        } else {
                            ramp = &coat.cream;
                            br = 0.64 + 0.30 * (1.0 - b.lat_frac);
                        }
                    }
                    if !is_ventral
                        && b.u > 0.22
                        && ((b.u * 24.0 - b.lat_frac * 4.2).sin()
                            + 0.45 * (b.u * 14.0 + b.lat_frac * 5.0).cos())
                        .abs()
                            < 0.16
                    {
                        ramp = if b.u < 0.42 { &coat.cream } else { &coat.belly };
                        br = 0.56;
                    }
                }

                if (b.u - 0.185).abs() * bio.body_len * fit_scale < 2.2
                    && (b.lat_frac - 0.02).abs() * b.active_r < 2.2
                {
                    rgba_pixels[p_idx] = [240, 175, 95, 255];
                    continue;
                }

                if b.dist > b.active_r - 1.0 && b.active_r > 2.2 {
                    br *= 0.66;
                }
                rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                continue;
            }

            // 6. Kuru neural whip, far pectoral wing, pelvic paddle, far tail fluke
            if sample_chain(&g.kuru_pts, sx, sy).is_some() {
                rgba_pixels[p_idx] = choose_shade(&coat.belly, 0.52, px, py);
                continue;
            }
            if let Some(fw) = sample_curved_blade(&g.far_wing, sx, sy) {
                let ramp = if is_calf { &coat.belly } else { &coat.armor };
                rgba_pixels[p_idx] =
                    choose_shade(ramp, 0.18 + 0.18 * (1.0 - fw.norm_lat.abs()), px, py);
                continue;
            }
            if sample_chain(&g.pelvic_pts, sx, sy).is_some() {
                rgba_pixels[p_idx] = choose_shade(&coat.armor, 0.22, px, py);
                continue;
            }
            for tb in g.tail_blades.iter().filter(|t| t.z < 0) {
                if let Some(th) = sample_curved_blade(tb, sx, sy) {
                    let ramp = if is_calf { &coat.cream } else { &coat.armor };
                    let br = if is_calf {
                        0.46 + 0.26 * (1.0 - th.norm_lat.abs())
                    } else {
                        0.18 + 0.24 * (1.0 - th.norm_lat.abs())
                    };
                    rgba_pixels[p_idx] = choose_shade(ramp, br, px, py);
                    break;
                }
            }
        }
    }

    apply_pixel_outline(&mut rgba_pixels, w, h);

    TulkunFrame {
        width: w,
        height: h,
        rgba_pixels,
    }
}
