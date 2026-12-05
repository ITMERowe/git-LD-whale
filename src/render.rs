//! The top-down pixel-art whale: its body, paddle fins, dorsal fins and forked tail, colored by
//! the account's top languages with Tron lines and orca patches, grown by contribution count and
//! swimming a koi-style loop around a square pond, with 4x4 ordered Bayer dithering.

use std::f64::consts::{PI, TAU};

use crate::coat::{blend_ramps, ShadeRamp, TopCoat, TulkunCoat};
use crate::history::AccountSnapshot;
use crate::swim::{select_behavior, swim_at, Course};

/// Animation frame rate (25 FPS = exact 40ms / 4cs per GIF frame for smooth playback).
pub const FRAMES_PER_SECOND: u32 = 25;
/// Total frames in one seamless deep-ocean swimming loop (75 frames = 3.0 seconds at 25 FPS).
pub const LOOP_FRAME_COUNT: u32 = 75;
/// Native square pond for `CameraView::Top`, plus the 20 rows the stats strip trims off.
pub const TOP_POND_PIXELS: u32 = 300;
/// The top view's loop: three of the 75-frame body waves, nine seconds, room for a koi lap.
pub const TOP_LOOP_FRAME_COUNT: u32 = LOOP_FRAME_COUNT * 3;
/// Lap radius of the top-view pond, in native pixels.
const TOP_LAP_RADIUS: f64 = 72.0;
/// Canvas the top-view whale is drawn on before it is bent onto its lap; the fit leaves the
/// whale at most 150px long.
const TOP_SPRITE_SIZE: (u32, u32) = (178, 180);
/// The top-view body's length as a share of the other views', so its fins and tail look larger.
const TOP_BODY_SHARE: f64 = 0.8;
/// Deep water the top view tints toward with depth.
const DEEP_WATER: [u8; 3] = [8, 24, 48];

pub const OUTLINE_COLOR: [u8; 4] = [15, 18, 26, 255];

const BAYER_4X4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A rendered RGBA pixel buffer of `width * height`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TulkunFrame {
    pub width: u32,
    pub height: u32,
    pub rgba_pixels: Vec<[u8; 4]>,
}

/// Biological growth parameters derived from commit/contribution count.
#[derive(Clone, Copy, Debug)]
pub struct TulkunBiology {
    pub maturity: f64,
    pub female_phase: f64,
    pub bull_phase: f64,
    pub body_len: f64,
    pub max_radius: f64,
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
            maturity,
            female_phase,
            bull_phase,
            body_len,
            max_radius,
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

struct SampleHit {
    u: f64,
    dist: f64,
    active_r: f64,
    lat_frac: f64,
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

fn smooth_band(e0: f64, e1: f64, x: f64) -> f64 {
    smooth_step((x - e0) / (e1 - e0))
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
pub fn render_frame(
    snapshot: &AccountSnapshot,
    coat: &TulkunCoat,
    frame_index: u32,
) -> TulkunFrame {
    let (w, h) = (TOP_POND_PIXELS, TOP_POND_PIXELS);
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
