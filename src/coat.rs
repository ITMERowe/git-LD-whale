//! The whale's five colors as 4-shade pixel-art dither ramps: from the account's top languages
//! in GitHub's language colors, or the fixed canon palette.

use crate::history::AccountSnapshot;

/// A 4-shade pixel-art ramp `[shadow, mid_dark, mid_light, highlight]` in RGBA.
pub type ShadeRamp = [[u8; 4]; 4];

/// Complete palette for rendering a Tulkun.
#[derive(Clone, Debug)]
pub struct TulkunCoat {
    /// Adult dorsal carapace armor (or primary language dark ramp).
    pub armor: ShadeRamp,
    /// Calf teal skin & adult ventral pleated belly (derived from primary/secondary language).
    pub belly: ShadeRamp,
    /// White/ivory jaw war-stripes, calf dorsal patches, and pectoral wing leading edges.
    pub cream: ShadeRamp,
    /// Reddish-maroon (or secondary/tertiary language) sensor crest organ core.
    pub crest_core: ShadeRamp,
    /// Female/adolescent olive/gold crest tip accent.
    pub crest_tip: ShadeRamp,
}

pub const CANON_CREAM: ShadeRamp = [
    [124, 132, 138, 255],
    [172, 180, 186, 255],
    [216, 222, 226, 255],
    [248, 250, 252, 255],
];

/// Parse a `#RRGGBB` string into `[r, g, b]`.
pub fn parse_hex_color(hex: &str) -> Option<[u8; 3]> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Build a 4-shade pixel-art ramp `[shadow, mid_dark, mid_light, highlight]` from a base RGB color.
pub fn build_ramp_from_rgb([r, g, b]: [u8; 3], darken_bias: f64) -> ShadeRamp {
    let scales = [
        0.34 * darken_bias,
        0.58 * darken_bias,
        0.88 * darken_bias,
        (1.18 * darken_bias).min(1.35),
    ];
    scales.map(|s| {
        let nr = (f64::from(r) * s + (s - 0.5).max(0.0) * 35.0)
            .round()
            .clamp(14.0, 255.0) as u8;
        let ng = (f64::from(g) * s + (s - 0.5).max(0.0) * 35.0)
            .round()
            .clamp(14.0, 255.0) as u8;
        let nb = (f64::from(b) * s + (s - 0.5).max(0.0) * 35.0)
            .round()
            .clamp(18.0, 255.0) as u8;
        [nr, ng, nb, 255]
    })
}

/// Blend two ramps by `weight_b` (0.0..=1.0).
pub fn blend_ramps(a: ShadeRamp, b: ShadeRamp, weight_b: f64) -> ShadeRamp {
    let w = weight_b.clamp(0.0, 1.0);
    let mut out = [[0_u8; 4]; 4];
    for i in 0..4 {
        for c in 0..3 {
            let va = f64::from(a[i][c]);
            let vb = f64::from(b[i][c]);
            out[i][c] = (va + (vb - va) * w).round().clamp(0.0, 255.0) as u8;
        }
        out[i][3] = 255;
    }
    out
}

/// The top view's five colors, one per top language in GitHub's own language colors: the
/// body, glowing lines between body and pale, the pale parts, and two orca-style patches.
#[derive(Clone, Debug)]
pub struct TopCoat {
    pub base: ShadeRamp,
    pub tron: ShadeRamp,
    pub pale: ShadeRamp,
    pub orca_eye: ShadeRamp,
    pub orca_saddle: ShadeRamp,
}

impl TopCoat {
    /// Languages past the account's last fall back to the canon colors.
    pub fn new(snapshot: &AccountSnapshot) -> Self {
        let canon = Self::canon();
        let lang = |i: usize, bias: f64, fallback: ShadeRamp| {
            snapshot
                .languages
                .get(i)
                .and_then(|l| parse_hex_color(&l.hex_color))
                .map_or(fallback, |c| build_ramp_from_rgb(c, bias))
        };
        Self {
            base: lang(0, 1.15, canon.base),
            tron: lang(1, 1.3, canon.tron),
            pale: lang(2, 1.0, canon.pale),
            orca_eye: lang(3, 1.0, canon.orca_eye),
            orca_saddle: lang(4, 1.0, canon.orca_saddle),
        }
    }

    /// The fixed canon palette, the same for every account: blue body, red lines, white pale
    /// parts, yellow eye patches and teal saddle.
    pub fn canon() -> Self {
        let ramp = |hex: &str, bias: f64| {
            build_ramp_from_rgb(parse_hex_color(hex).expect("canon colors parse"), bias)
        };
        Self {
            base: ramp("#446abb", 1.15),
            tron: ramp("#e5534b", 1.3),
            pale: ramp("#f0f0f0", 1.0),
            orca_eye: ramp("#f2cc60", 1.0),
            orca_saddle: ramp("#2ab3a6", 1.0),
        }
    }

    /// The sprite's ramps recolored: the body in the base, white parts in the pale.
    pub fn as_coat(&self) -> TulkunCoat {
        TulkunCoat {
            armor: self.base,
            belly: self.base,
            cream: self.pale,
            crest_core: self.base,
            crest_tip: self.pale,
        }
    }
}
