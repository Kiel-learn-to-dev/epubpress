use std::collections::{HashMap, HashSet};

use epubpress_core::{Block, BookIR};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImageFilterReport {
    pub blank_removed: usize,
    pub tiny_removed: usize,
    pub watermark_removed: usize,
}

/// Lọc ảnh trang trắng đơn sắc, icon quá nhỏ (< 60x60) và watermark lặp > 3 lần theo SHA-256.
pub fn filter_junk_images(ir: &mut BookIR) -> ImageFilterReport {
    let mut report = ImageFilterReport::default();

    let id_to_sha: HashMap<String, String> = ir
        .assets
        .iter()
        .map(|a| (a.id.clone(), a.sha256.clone()))
        .collect();

    let mut sha_usage: HashMap<String, usize> = HashMap::new();
    for ch in &ir.chapters {
        for block in &ch.blocks {
            if let Block::Figure { asset_id, .. } = block {
                if let Some(sha) = id_to_sha.get(asset_id) {
                    *sha_usage.entry(sha.clone()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut excluded_ids: HashSet<String> = HashSet::new();
    for asset in &mut ir.assets {
        if asset.width > 0 && asset.height > 0 && (asset.width < 60 || asset.height < 60) {
            asset.excluded = true;
            excluded_ids.insert(asset.id.clone());
            report.tiny_removed += 1;
            continue;
        }
        if sha_usage.get(&asset.sha256).copied().unwrap_or(0) > 3 {
            asset.excluded = true;
            excluded_ids.insert(asset.id.clone());
            report.watermark_removed += 1;
            continue;
        }
        if is_blank_white_image(&asset.data) {
            asset.excluded = true;
            excluded_ids.insert(asset.id.clone());
            report.blank_removed += 1;
        }
    }

    for ch in &mut ir.chapters {
        ch.blocks.retain(|b| match b {
            Block::Figure { asset_id, .. } => !excluded_ids.contains(asset_id),
            _ => true,
        });
    }

    report
}

fn is_blank_white_image(bytes: &[u8]) -> bool {
    let Ok(img) = image::load_from_memory(bytes) else {
        return false;
    };
    let gray = img.to_luma8();
    let pixels = gray.as_raw();
    if pixels.is_empty() {
        return false;
    }
    let n = pixels.len() as f64;
    let mean = pixels.iter().map(|&p| p as f64).sum::<f64>() / n;
    if mean <= 250.0 {
        return false;
    }
    let variance = pixels
        .iter()
        .map(|&p| {
            let d = p as f64 - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    variance.sqrt() < 2.0
}

#[cfg(test)]
mod tests {
    use epubpress_core::{compute_bytes_sha256, Chapter, ImageAsset};
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    use super::*;

    fn encode_png(img: &RgbImage) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn filters_blank_tiny_and_watermark() {
        let white = encode_png(&RgbImage::from_pixel(100, 100, Rgb([255, 255, 255])));
        let tiny = encode_png(&RgbImage::from_pixel(32, 32, Rgb([10, 10, 10])));
        let mut real_img = RgbImage::from_pixel(120, 120, Rgb([200, 200, 200]));
        real_img.put_pixel(10, 10, Rgb([0, 0, 0]));
        let real = encode_png(&real_img);
        let wm = encode_png(&RgbImage::from_pixel(80, 80, Rgb([120, 120, 120])));
        let wm_sha = compute_bytes_sha256(&wm);

        let mut ir = BookIR {
            assets: vec![
                ImageAsset {
                    id: "w".into(),
                    media_type: "image/png".into(),
                    sha256: compute_bytes_sha256(&white),
                    data: white,
                    width: 100,
                    height: 100,
                    excluded: false,
                },
                ImageAsset {
                    id: "t".into(),
                    media_type: "image/png".into(),
                    sha256: compute_bytes_sha256(&tiny),
                    data: tiny,
                    width: 32,
                    height: 32,
                    excluded: false,
                },
                ImageAsset {
                    id: "r".into(),
                    media_type: "image/png".into(),
                    sha256: compute_bytes_sha256(&real),
                    data: real,
                    width: 120,
                    height: 120,
                    excluded: false,
                },
                ImageAsset {
                    id: "m".into(),
                    media_type: "image/png".into(),
                    sha256: wm_sha,
                    data: wm,
                    width: 80,
                    height: 80,
                    excluded: false,
                },
            ],
            chapters: vec![Chapter {
                id: "c1".into(),
                title: "C1".into(),
                blocks: vec![
                    Block::Figure {
                        asset_id: "r".into(),
                        caption: None,
                        alt: "".into(),
                    },
                    Block::Figure {
                        asset_id: "m".into(),
                        caption: None,
                        alt: "".into(),
                    },
                    Block::Figure {
                        asset_id: "m".into(),
                        caption: None,
                        alt: "".into(),
                    },
                    Block::Figure {
                        asset_id: "m".into(),
                        caption: None,
                        alt: "".into(),
                    },
                    Block::Figure {
                        asset_id: "m".into(),
                        caption: None,
                        alt: "".into(),
                    },
                ],
            }],
            ..Default::default()
        };

        let report = filter_junk_images(&mut ir);
        assert_eq!(
            report,
            ImageFilterReport {
                blank_removed: 1,
                tiny_removed: 1,
                watermark_removed: 1
            }
        );
        assert_eq!(ir.chapters[0].blocks.len(), 1);
    }
}
