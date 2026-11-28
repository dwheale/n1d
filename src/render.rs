//! Draws key and strip images (background colour, optional picture, optional label) as JPEG.

use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use anyhow::{bail, Context, Result};
use image::{imageops, Rgb, RgbImage, Rgba, RgbaImage};

use crate::config::Button;

const DEFAULT_BG: Rgb<u8> = Rgb([0, 0, 0]);
const DEFAULT_FG: Rgb<u8> = Rgb([255, 255, 255]);
const JPEG_QUALITY: u8 = 90;

/// System fonts tried, in order, when the config doesn't name one.
const SYSTEM_FONTS: &[&str] = &[
    r"C:\Windows\Fonts\segoeui.ttf",
    r"C:\Windows\Fonts\arial.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/SFNS.ttf",
    "/Library/Fonts/Arial.ttf",
];

pub fn load_font(path: Option<&Path>) -> Result<FontVec> {
    let candidates: Vec<PathBuf> = match path {
        Some(p) => vec![p.to_path_buf()],
        None => SYSTEM_FONTS.iter().map(PathBuf::from).collect(),
    };
    for p in &candidates {
        if let Ok(data) = std::fs::read(p) {
            return FontVec::try_from_vec_and_index(data, 0)
                .with_context(|| format!("loading font {}", p.display()));
        }
    }
    bail!("no usable font found; set `font = \"path/to/font.ttf\"` in the config")
}

fn parse_color(s: Option<&str>, default: Rgb<u8>) -> Result<Rgb<u8>> {
    let Some(s) = s else { return Ok(default) };
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        bail!("colour {s:?} is not #rrggbb");
    }
    let v = u32::from_str_radix(hex, 16).with_context(|| format!("colour {s:?} is not #rrggbb"))?;
    Ok(Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8]))
}

/// Render `button` as a `size`×`size` JPEG.
pub fn render(button: &Button, size: u32, font: &FontVec) -> Result<Vec<u8>> {
    let mut img = RgbImage::from_pixel(
        size,
        size,
        parse_color(button.color.as_deref(), DEFAULT_BG)?,
    );
    let fg = parse_color(button.text_color.as_deref(), DEFAULT_FG)?;
    let label = button.label.as_deref().filter(|l| !l.is_empty());

    // With a label, the picture takes the top part and the label sits below it.
    let label_px = (size as f32 * 0.22).round();
    let pic_area = if label.is_some() && button.image.is_some() {
        size - label_px as u32
    } else {
        size
    };

    if let Some(path) = &button.image {
        let pic = image::open(path)
            .with_context(|| format!("opening {}", path.display()))?
            .to_rgba8();
        let pic = fit(&pic, pic_area);
        let x = (size - pic.width()) / 2;
        let y = (pic_area - pic.height()) / 2;
        blend(&mut img, &pic, x, y);
    }

    if let Some(text) = label {
        let lines: Vec<&str> = text.lines().collect();
        if button.image.is_some() {
            draw_lines(
                &mut img,
                font,
                &lines,
                fg,
                pic_area as f32,
                size as f32,
                label_px,
            );
        } else {
            let px = (size as f32 * 0.24).min(size as f32 * 0.8 / lines.len() as f32);
            draw_lines(&mut img, font, &lines, fg, 0.0, size as f32, px);
        }
    }

    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&img)
        .context("encoding JPEG")?;
    Ok(out)
}

/// Scale `pic` to fit in a `box_px` square, keeping its aspect ratio.
fn fit(pic: &RgbaImage, box_px: u32) -> RgbaImage {
    let scale = box_px as f32 / pic.width().max(pic.height()) as f32;
    let w = ((pic.width() as f32 * scale).round() as u32).max(1);
    let h = ((pic.height() as f32 * scale).round() as u32).max(1);
    imageops::resize(pic, w, h, imageops::FilterType::Lanczos3)
}

fn blend(dst: &mut RgbImage, src: &RgbaImage, x0: u32, y0: u32) {
    for (x, y, &Rgba([r, g, b, a])) in src.enumerate_pixels() {
        let (dx, dy) = (x0 + x, y0 + y);
        if dx < dst.width() && dy < dst.height() {
            let px = dst.get_pixel_mut(dx, dy);
            let a = a as f32 / 255.0;
            for (c, s) in px.0.iter_mut().zip([r, g, b]) {
                *c = (s as f32 * a + *c as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
}

/// Draw `lines` centred horizontally and vertically within rows `top..bottom`, shrinking the
/// font until the widest line fits.
fn draw_lines(
    img: &mut RgbImage,
    font: &FontVec,
    lines: &[&str],
    fg: Rgb<u8>,
    top: f32,
    bottom: f32,
    px: f32,
) {
    let max_w = img.width() as f32 * 0.92;
    let mut scale = PxScale::from(px);
    let width = |s: PxScale, line: &str| line_width(font, s, line);
    let widest = lines.iter().map(|l| width(scale, l)).fold(0.0, f32::max);
    if widest > max_w {
        scale = PxScale::from(px * max_w / widest);
    }
    let sf = font.as_scaled(scale);
    let line_h = sf.ascent() - sf.descent();
    let mut baseline = top + ((bottom - top) - line_h * lines.len() as f32) / 2.0 + sf.ascent();
    for line in lines {
        let x = (img.width() as f32 - width(scale, line)) / 2.0;
        draw_line(img, font, scale, line, x, baseline, fg);
        baseline += line_h;
    }
}

fn line_width(font: &FontVec, scale: PxScale, line: &str) -> f32 {
    let sf = font.as_scaled(scale);
    let mut w = 0.0;
    let mut prev = None;
    for c in line.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

fn draw_line(
    img: &mut RgbImage,
    font: &FontVec,
    scale: PxScale,
    line: &str,
    mut x: f32,
    baseline: f32,
    fg: Rgb<u8>,
) {
    let sf = font.as_scaled(scale);
    let mut prev = None;
    for c in line.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            x += sf.kern(p, id);
        }
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(x, baseline));
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    let p = img.get_pixel_mut(px as u32, py as u32);
                    for (c, f) in p.0.iter_mut().zip(fg.0) {
                        *c = (f as f32 * cov + *c as f32 * (1.0 - cov)).round() as u8;
                    }
                }
            });
        }
        x += sf.h_advance(id);
        prev = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(
            parse_color(Some("#102030"), DEFAULT_BG).unwrap(),
            Rgb([0x10, 0x20, 0x30])
        );
        assert_eq!(parse_color(None, DEFAULT_FG).unwrap(), DEFAULT_FG);
        assert!(parse_color(Some("#12345"), DEFAULT_BG).is_err());
        assert!(parse_color(Some("#zzzzzz"), DEFAULT_BG).is_err());
    }

    #[test]
    fn fit_keeps_aspect() {
        let pic = RgbaImage::new(200, 100);
        let f = fit(&pic, 96);
        assert_eq!((f.width(), f.height()), (96, 48));
    }
}
