use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, Luma};
use rayon::prelude::*;

use crate::error::MangaError;
use crate::split::{split_double_spread, ReadingDirection};

#[derive(Debug, Clone)]
pub struct MangaOptions {
    pub direction: ReadingDirection,
    pub auto_crop_margins: bool,
    pub gamma: f32,
    pub target_width: u32,
    pub target_height: u32,
}

impl Default for MangaOptions {
    fn default() -> Self {
        Self {
            direction: ReadingDirection::Rtl,
            auto_crop_margins: true,
            gamma: 0.88,
            target_width: 758,
            target_height: 1024,
        }
    }
}

pub fn auto_crop_white_borders(gray: &GrayImage) -> GrayImage {
    let (w, h) = gray.dimensions();
    let threshold = 245u8;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);

    for (x, y, p) in gray.enumerate_pixels() {
        if p[0] < threshold {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }

    if min_x >= max_x || min_y >= max_y {
        return gray.clone();
    }
    image::imageops::crop_imm(gray, min_x, min_y, max_x - min_x + 1, max_y - min_y + 1).to_image()
}

/// Lượng tử hóa về đúng 16 mức xám chuẩn màn E-Ink Carta 1200 (0, 17, 34, ..., 255).
pub fn quantize_16_levels(gray: &mut GrayImage) {
    for p in gray.pixels_mut() {
        let level = ((p[0] as u16 * 15 + 127) / 255) as u8;
        *p = Luma([level * 17]);
    }
}

pub fn process_manga_page(img: &DynamicImage, opts: &MangaOptions) -> GrayImage {
    let mut gray = img.to_luma8();
    if opts.auto_crop_margins {
        gray = auto_crop_white_borders(&gray);
    }
    let resized = DynamicImage::ImageLuma8(gray)
        .resize(opts.target_width, opts.target_height, FilterType::Lanczos3)
        .to_luma8();
    let mut out = resized;

    // Gamma LUT (0.85..=0.90)
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let norm = i as f32 / 255.0;
        *slot = (norm.powf(opts.gamma) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    for p in out.pixels_mut() {
        *p = Luma([lut[p[0] as usize]]);
    }
    quantize_16_levels(&mut out);
    out
}

/// Xử lý song song danh sách ảnh Manga bằng `rayon`, trả về các trang JPEG 16-level grayscale.
pub fn process_manga_batch(
    pages: Vec<DynamicImage>,
    opts: &MangaOptions,
) -> Result<Vec<Vec<u8>>, MangaError> {
    let split_pages: Vec<DynamicImage> = pages
        .into_iter()
        .flat_map(|img| split_double_spread(img, opts.direction))
        .collect();

    split_pages
        .par_iter()
        .map(|img| {
            let processed = process_manga_page(img, opts);
            let mut buf = Vec::new();
            JpegEncoder::new_with_quality(&mut buf, 78).encode_image(&processed)?;
            Ok(buf)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn quantize_16_levels_caps_unique_luma_values() {
        let mut g = GrayImage::new(256, 1);
        for x in 0..256 {
            g.put_pixel(x, 0, Luma([x as u8]));
        }
        quantize_16_levels(&mut g);
        let unique: HashSet<u8> = g.pixels().map(|p| p[0]).collect();
        assert_eq!(unique.len(), 16);
    }

    #[test]
    fn auto_crop_removes_white_borders_and_resizes() {
        let mut g = GrayImage::from_pixel(1000, 1200, Luma([255]));
        for y in 100..900 {
            for x in 100..700 {
                g.put_pixel(x, y, Luma([40]));
            }
        }
        let cropped = auto_crop_white_borders(&g);
        assert_eq!(cropped.dimensions(), (600, 800));

        let out = process_manga_page(&DynamicImage::ImageLuma8(g), &MangaOptions::default());
        assert!(out.width() <= 758 && out.height() <= 1024);
    }
}
