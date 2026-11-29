use std::io::Cursor;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use epubpress_core::{compute_bytes_sha256, BookIR, ImageAsset};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, Luma, Rgb, RgbImage};
use imageproc::drawing::{draw_hollow_rect_mut, draw_text_mut};
use imageproc::rect::Rect;

use crate::error::EpubError;

pub const SAVI_6S_WIDTH: u32 = 758;
pub const SAVI_6S_HEIGHT: u32 = 1024;

/// Resize ảnh nội dung giữ tỷ lệ về tối đa 758x1024 px; tùy chọn Grayscale JPEG 82% hoặc PNG gamma 0.90.
pub fn optimize_content_image(asset: &mut ImageAsset, grayscale: bool) -> Result<(), EpubError> {
    let img = image::load_from_memory(&asset.data)?;
    let resized = if img.width() > SAVI_6S_WIDTH || img.height() > SAVI_6S_HEIGHT {
        img.resize(SAVI_6S_WIDTH, SAVI_6S_HEIGHT, FilterType::Lanczos3)
    } else {
        img
    };

    asset.width = resized.width();
    asset.height = resized.height();

    if asset.media_type == "image/png" && !grayscale {
        let mut gray = resized.to_luma8();
        apply_gamma_luma(&mut gray, 0.90);
        let mut out = Cursor::new(Vec::new());
        gray.write_to(&mut out, ImageFormat::Png)?;
        asset.data = out.into_inner();
    } else {
        let mut out = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut out, 82);
        if grayscale {
            let gray = resized.to_luma8();
            enc.encode_image(&gray)?;
        } else {
            enc.encode_image(&resized.to_rgb8())?;
        }
        asset.media_type = "image/jpeg".to_string();
        asset.data = out;
    }

    asset.sha256 = compute_bytes_sha256(&asset.data);
    Ok(())
}

/// Đảm bảo ảnh bìa có chiều cao >= 1024 px; nếu chưa có bìa, tự sinh ảnh bìa E-Ink tối giản 758x1024
/// với tên sách + tác giả vẽ bằng chính font Static TTF tiếng Việt (`font_ttf_bytes`).
pub fn ensure_cover_image(ir: &mut BookIR, font_ttf_bytes: &[u8]) -> Result<(), EpubError> {
    if let Some(cover) = ir.cover.as_mut() {
        if let Ok(img) = image::load_from_memory(&cover.data) {
            if img.height() < SAVI_6S_HEIGHT {
                let scale = SAVI_6S_HEIGHT as f32 / img.height().max(1) as f32;
                let new_w = ((img.width() as f32) * scale).round() as u32;
                let resized = img.resize_exact(new_w.max(1), SAVI_6S_HEIGHT, FilterType::Lanczos3);
                let mut out = Vec::new();
                JpegEncoder::new_with_quality(&mut out, 88).encode_image(&resized.to_rgb8())?;
                cover.width = resized.width();
                cover.height = resized.height();
                cover.media_type = "image/jpeg".to_string();
                cover.sha256 = compute_bytes_sha256(&out);
                cover.data = out;
            }
            return Ok(());
        }
    }

    let font = FontRef::try_from_slice(font_ttf_bytes)
        .map_err(|e| EpubError::InvalidFont(format!("Không nạp được font bìa: {e}")))?;

    let mut canvas = RgbImage::from_pixel(SAVI_6S_WIDTH, SAVI_6S_HEIGHT, Rgb([248, 247, 243]));
    let ink = Rgb([35, 35, 35]);
    // Khung viền tinh tế: 1 nét đậm ngoài + 1 nét mảnh trong
    draw_hollow_rect_mut(
        &mut canvas,
        Rect::at(36, 36).of_size(SAVI_6S_WIDTH - 72, SAVI_6S_HEIGHT - 72),
        ink,
    );
    draw_hollow_rect_mut(
        &mut canvas,
        Rect::at(37, 37).of_size(SAVI_6S_WIDTH - 74, SAVI_6S_HEIGHT - 74),
        ink,
    );
    draw_hollow_rect_mut(
        &mut canvas,
        Rect::at(48, 48).of_size(SAVI_6S_WIDTH - 96, SAVI_6S_HEIGHT - 96),
        ink,
    );

    let max_w = (SAVI_6S_WIDTH - 160) as f32;
    let title_scale = PxScale::from(56.0);
    let mut y = 260.0_f32;
    for line in wrap_text(&font, title_scale, &ir.metadata.title, max_w) {
        let w = text_width(&font, title_scale, &line);
        let x = ((SAVI_6S_WIDTH as f32 - w) / 2.0).max(0.0);
        draw_text_mut(
            &mut canvas,
            ink,
            x as i32,
            y as i32,
            title_scale,
            &font,
            &line,
        );
        y += 72.0;
    }
    if !ir.metadata.authors.is_empty() {
        let author_scale = PxScale::from(34.0);
        let mut ay = (SAVI_6S_HEIGHT as f32 - 220.0).max(y + 60.0);
        for line in wrap_text(&font, author_scale, &ir.metadata.authors.join(", "), max_w) {
            let w = text_width(&font, author_scale, &line);
            let x = ((SAVI_6S_WIDTH as f32 - w) / 2.0).max(0.0);
            draw_text_mut(
                &mut canvas,
                ink,
                x as i32,
                ay as i32,
                author_scale,
                &font,
                &line,
            );
            ay += 46.0;
        }
    }

    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 88).encode_image(&canvas)?;
    ir.cover = Some(ImageAsset {
        id: "cover-img".to_string(),
        media_type: "image/jpeg".to_string(),
        sha256: compute_bytes_sha256(&out),
        data: out,
        width: SAVI_6S_WIDTH,
        height: SAVI_6S_HEIGHT,
        excluded: false,
    });
    Ok(())
}

fn text_width(font: &FontRef<'_>, scale: PxScale, text: &str) -> f32 {
    let scaled = font.as_scaled(scale);
    text.chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum()
}

fn wrap_text(font: &FontRef<'_>, scale: PxScale, text: &str, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && text_width(font, scale, &candidate) > max_w {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}
fn apply_gamma_luma(gray: &mut image::GrayImage, gamma: f32) {
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let norm = i as f32 / 255.0;
        *slot = (norm.powf(gamma) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    for p in gray.pixels_mut() {
        *p = Luma([lut[p[0] as usize]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimize_image_downscales_to_savi_bounds() {
        let big = RgbImage::from_pixel(1600, 2400, Rgb([120, 140, 160]));
        let mut raw = Cursor::new(Vec::new());
        big.write_to(&mut raw, ImageFormat::Png).unwrap();
        let data = raw.into_inner();
        let mut asset = ImageAsset {
            id: "i1".into(),
            media_type: "image/png".into(),
            sha256: compute_bytes_sha256(&data),
            data,
            width: 1600,
            height: 2400,
            excluded: false,
        };
        optimize_content_image(&mut asset, true).unwrap();
        assert!(asset.width <= SAVI_6S_WIDTH);
        assert!(asset.height <= SAVI_6S_HEIGHT);
        assert_eq!(asset.media_type, "image/jpeg");
    }

    #[test]
    fn auto_cover_generates_1024px_tall_cover() {
        let font = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/assets/fonts/crimson-pro/Bold.ttf"),
        )
        .unwrap();
        let mut ir = BookIR::default();
        ir.metadata.title = "Tiếng Việt Ế Ắ Ổ".into();
        ir.metadata.authors = vec!["Nguyễn Văn Ạ".into()];
        ensure_cover_image(&mut ir, &font).unwrap();
        let cover = ir.cover.expect("cover generated");
        let decoded = image::load_from_memory(&cover.data).unwrap();
        assert_eq!(decoded.height(), cover.height);
        // Có nét chữ: không phải ảnh gần như đơn sắc
        let dark = decoded.to_luma8().pixels().filter(|p| p[0] < 100).count();
        assert!(dark > 5_000);
        assert_eq!(cover.width, SAVI_6S_WIDTH);
        assert!(cover.height >= SAVI_6S_HEIGHT);
    }
}
