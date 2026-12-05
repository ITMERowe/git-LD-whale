//! Encodes rendered `TulkunFrame`s into crisp 2x-scaled looping `.gif`, lossless transparent `.webp`,
//! and `preview.html` (preserving exact RGBA pixel art and transparency).

use std::borrow::Cow;
use std::collections::BTreeMap;

use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::hud::HudStrip;
use crate::render::{
    TulkunFrame, FRAMES_PER_SECOND, FRAME_HEIGHT_PIXELS, FRAME_WIDTH_PIXELS,
    SHARE_CARD_HEIGHT_PIXELS, SHARE_CARD_WIDTH_PIXELS,
};

/// Each native pixel becomes `2x2` exported pixels so the pixel art stays razor-sharp.
pub const EXPORT_SCALE: u32 = 2;
pub const EXPORT_WIDTH: u32 = FRAME_WIDTH_PIXELS * EXPORT_SCALE;
pub const EXPORT_HEIGHT: u32 = FRAME_HEIGHT_PIXELS * EXPORT_SCALE;

/// Share card scale (320x160 * 4 = 1280x640, exact GitHub Social Preview & X/LinkedIn card dimensions).
pub const SHARE_CARD_SCALE: u32 = 4;
pub const SHARE_CARD_EXPORT_WIDTH: u32 = SHARE_CARD_WIDTH_PIXELS * SHARE_CARD_SCALE;
pub const SHARE_CARD_EXPORT_HEIGHT: u32 = SHARE_CARD_HEIGHT_PIXELS * SHARE_CARD_SCALE;

const GIF_COLOR_LIMIT: usize = 255;
const GIF_TRANSPARENT_INDEX: u8 = 0;

/// Encode a static lossless WebP (preserving full RGBA transparency) by repeating each native pixel
/// `EXPORT_SCALE` times in X and Y.
pub fn encode_webp(frame: &TulkunFrame) -> Result<Vec<u8>, String> {
    let (w, h, pixels) = compose_export(frame);
    encode_scaled_rgba_webp(&pixels, w, h, 1)
}

/// Encode the stats card as a lossless WebP.
pub fn encode_hud_webp(hud: &HudStrip) -> Result<Vec<u8>, String> {
    encode_scaled_rgba_webp(&hud.pixels, hud.width, hud.height, 1)
}

/// Scale a frame by `EXPORT_SCALE`.
pub fn compose_export(frame: &TulkunFrame) -> (u32, u32, Vec<[u8; 4]>) {
    let out_w = frame.width * EXPORT_SCALE;
    let out_h = frame.height * EXPORT_SCALE;
    let mut pixels = vec![[0_u8; 4]; (out_w * out_h) as usize];
    for y in 0..out_h {
        for x in 0..out_w {
            pixels[(y * out_w + x) as usize] =
                frame.rgba_pixels[((y / EXPORT_SCALE) * frame.width + x / EXPORT_SCALE) as usize];
        }
    }
    (out_w, out_h, pixels)
}

/// Encode a 1280x640 social preview & annual evolution share card lossless WebP from a 320x160 pixel buffer.
pub fn encode_share_card_webp(native_pixels: &[[u8; 4]]) -> Result<Vec<u8>, String> {
    encode_scaled_rgba_webp(
        native_pixels,
        SHARE_CARD_WIDTH_PIXELS,
        SHARE_CARD_HEIGHT_PIXELS,
        SHARE_CARD_SCALE,
    )
}

fn encode_scaled_rgba_webp(
    native_pixels: &[[u8; 4]],
    native_w: u32,
    native_h: u32,
    scale: u32,
) -> Result<Vec<u8>, String> {
    let out_w = native_w * scale;
    let out_h = native_h * scale;
    let mut export_pixels = vec![[0_u8; 4]; (out_w * out_h) as usize];
    for (idx, px) in export_pixels.iter_mut().enumerate() {
        let nx = (idx as u32 % out_w) / scale;
        let ny = (idx as u32 / out_w) / scale;
        *px = native_pixels[(ny * native_w + nx) as usize];
    }

    let mut webp_bytes = Vec::new();
    let flat: Vec<u8> = export_pixels.into_iter().flatten().collect();
    WebPEncoder::new_lossless(&mut webp_bytes)
        .write_image(&flat, out_w, out_h, ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(webp_bytes)
}

/// Encode a seamless animated GIF at `2x` native resolution repeating forever at `FRAMES_PER_SECOND`.
/// Overlays, when given, are export-size RGBA layers drawn over the frames, spread evenly over
/// the loop: the first over the first share of frames, and so on.
pub fn encode_gif(frames: &[TulkunFrame], overlays: &[Vec<[u8; 4]>]) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("GIF requires at least one frame".to_owned());
    }

    let (out_w, out_h, _) = compose_export(&frames[0]);
    let mut gif_bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut gif_bytes, out_w as u16, out_h as u16, &[])
            .map_err(|e| e.to_string())?;
        encoder
            .set_repeat(gif::Repeat::Infinite)
            .map_err(|e| e.to_string())?;

        for (frame_index, frame) in frames.iter().enumerate() {
            let (_, _, mut pixels) = compose_export(frame);
            if !overlays.is_empty() {
                let overlay = &overlays[frame_index * overlays.len() / frames.len()];
                for (p, o) in pixels.iter_mut().zip(overlay) {
                    if o[3] != 0 {
                        *p = *o;
                    }
                }
            }
            let [box_left, box_top, box_width, box_height] = find_drawn_box(&pixels, out_w, out_h);
            let mut palette_indices: BTreeMap<[u8; 3], u8> = BTreeMap::new();
            let mut palette_channels = vec![0_u8; 3];
            let mut indices = Vec::with_capacity((box_width * box_height) as usize);

            for y in box_top..box_top + box_height {
                for x in box_left..box_left + box_width {
                    let [r, g, b, a] = pixels[(y * out_w + x) as usize];
                    let pal_idx = if a == 0 {
                        GIF_TRANSPARENT_INDEX
                    } else if let Some(&idx) = palette_indices.get(&[r, g, b]) {
                        idx
                    } else if palette_indices.len() < GIF_COLOR_LIMIT {
                        let idx = palette_indices.len() as u8 + 1;
                        palette_indices.insert([r, g, b], idx);
                        palette_channels.extend([r, g, b]);
                        idx
                    } else {
                        nearest_palette_index(&palette_channels, [r, g, b])
                    };
                    indices.push(pal_idx);
                }
            }

            let delay = elapsed_hundredths(frame_index + 1) - elapsed_hundredths(frame_index);
            let gif_frame = gif::Frame {
                delay,
                dispose: gif::DisposalMethod::Background,
                transparent: Some(GIF_TRANSPARENT_INDEX),
                left: box_left as u16,
                top: box_top as u16,
                width: box_width as u16,
                height: box_height as u16,
                palette: Some(palette_channels),
                buffer: Cow::Owned(indices),
                ..gif::Frame::default()
            };
            encoder.write_frame(&gif_frame).map_err(|e| e.to_string())?;
        }
    }
    Ok(gif_bytes)
}

/// The palette entry (past the transparent one) closest to `rgb`, for colors past the GIF limit.
fn nearest_palette_index(palette_channels: &[u8], rgb: [u8; 3]) -> u8 {
    palette_channels
        .chunks(3)
        .enumerate()
        .skip(1)
        .min_by_key(|(_, c)| {
            (0..3)
                .map(|i| (i32::from(c[i]) - i32::from(rgb[i])).pow(2))
                .sum::<i32>()
        })
        .map_or(1, |(i, _)| i as u8)
}

fn find_drawn_box(pixels: &[[u8; 4]], w: u32, h: u32) -> [u32; 4] {
    let mut left = w;
    let mut top = h;
    let mut right = 0_u32;
    let mut bottom = 0_u32;

    for (idx, px) in pixels.iter().enumerate() {
        if px[3] != 0 {
            let x = idx as u32 % w;
            let y = idx as u32 / w;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
    }

    if left > right {
        [0, 0, 1, 1]
    } else {
        [left, top, right + 1 - left, bottom + 1 - top]
    }
}

fn elapsed_hundredths(frame_index: usize) -> u16 {
    let fps = FRAMES_PER_SECOND as usize;
    ((frame_index * 200 + fps) / (2 * fps)) as u16
}

/// Build an HTML preview page showing `tulkun.gif` and `tulkun.webp` on GitHub Light and Dark backgrounds.
pub fn encode_preview_html(caption: &str, export_width: u32, export_height: u32) -> String {
    let escaped = caption
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>git-tulkun preview</title>
<style>
  body {{ margin: 0; font: 14px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif; }}
  h1, h2 {{ margin: 0; font-size: 14px; font-weight: 600; }}
  header, section {{ display: grid; gap: 12px; padding: 16px; }}
  .light {{ background: #ffffff; color: #1f2328; }}
  .dark {{ background: #0d1117; color: #f0f6fc; }}
  .images {{ display: flex; flex-wrap: wrap; gap: 16px; }}
  figure {{ margin: 0; }}
  img {{ display: block; max-width: 100%; height: auto; image-rendering: pixelated; }}
</style>
</head>
<body>
<header class="dark"><h1>{escaped}</h1></header>
<section class="dark">
<h2>GitHub Dark Mode</h2>
<div class="images">
<figure><img src="tulkun.gif" width="{export_width}" height="{export_height}" alt="The Tulkun swimming"><figcaption>tulkun.gif (Animated 15 FPS)</figcaption></figure>
<figure><img src="tulkun.webp" width="{export_width}" height="{export_height}" alt="The Tulkun still"><figcaption>tulkun.webp (Static Lossless WebP)</figcaption></figure>
</div>
</section>
<section class="light">
<h2>GitHub Light Mode</h2>
<div class="images">
<figure><img src="tulkun.gif" width="{export_width}" height="{export_height}" alt="The Tulkun swimming"><figcaption>tulkun.gif (Animated 15 FPS)</figcaption></figure>
<figure><img src="tulkun.webp" width="{export_width}" height="{export_height}" alt="The Tulkun still"><figcaption>tulkun.webp (Static Lossless WebP)</figcaption></figure>
</div>
</section>
</body>
</html>
"#
    )
}
