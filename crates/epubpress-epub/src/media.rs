use std::io::Cursor;

use epubpress_core::{compute_bytes_sha256, BookIR, ImageAsset};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageFormat, Luma, Rgb, RgbImage};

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

/// Đảm bảo ảnh bìa có chiều cao >= 1024 px; nếu chưa có bìa, tự sinh ảnh bìa E-Ink tối giản 758x1024.
pub fn ensure_cover_image(ir: &mut BookIR) -> Result<(), EpubError> {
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

    // Tự sinh ảnh bìa E-Ink tối giản (758 x 1024) có khung viền cổ điển
    let mut canvas = RgbImage::from_pixel(SAVI_6S_WIDTH, SAVI_6S_HEIGHT, Rgb([248, 247, 243]));
    let border = Rgb([35, 35, 35]);
    for x in 36..(SAVI_6S_WIDTH - 36) {
        for dy in 0..3 {
            canvas.put_pixel(x, 36 + dy, border);
            canvas.put_pixel(x, SAVI_6S_HEIGHT - 39 + dy, border);
        }
    }
    for y in 36..(SAVI_6S_HEIGHT - 36) {
        for dx in 0..3 {
            canvas.put_pixel(36 + dx, y, border);
            canvas.put_pixel(SAVI_6S_WIDTH - 39 + dx, y, border);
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
        let mut ir = BookIR::default();
        ensure_cover_image(&mut ir).unwrap();
        let cover = ir.cover.expect("cover generated");
        assert_eq!(cover.width, SAVI_6S_WIDTH);
        assert!(cover.height >= SAVI_6S_HEIGHT);
    }
}
