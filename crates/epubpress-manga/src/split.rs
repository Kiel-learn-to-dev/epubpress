use image::DynamicImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingDirection {
    Rtl,
    Ltr,
}

/// Tự tách trang đôi khi chiều rộng > 1.15 lần chiều cao theo đúng chiều đọc RTL/LTR.
pub fn split_double_spread(img: DynamicImage, dir: ReadingDirection) -> Vec<DynamicImage> {
    let (w, h) = (img.width(), img.height());
    if (w as f32) <= (h as f32) * 1.15 {
        return vec![img];
    }
    let half = w / 2;
    let left = img.crop_imm(0, 0, half, h);
    let right = img.crop_imm(half, 0, w - half, h);
    match dir {
        ReadingDirection::Rtl => vec![right, left],
        ReadingDirection::Ltr => vec![left, right],
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn split_double_spread_respects_rtl_and_ltr() {
        let mut raw = RgbImage::new(1600, 1000);
        for y in 0..1000 {
            for x in 0..800 {
                raw.put_pixel(x, y, Rgb([0, 0, 0]));
            }
            for x in 800..1600 {
                raw.put_pixel(x, y, Rgb([255, 255, 255]));
            }
        }
        let rtl = split_double_spread(DynamicImage::ImageRgb8(raw.clone()), ReadingDirection::Rtl);
        assert_eq!(rtl.len(), 2);
        assert_eq!(rtl[0].to_luma8().get_pixel(10, 10)[0], 255);
        assert_eq!(rtl[1].to_luma8().get_pixel(10, 10)[0], 0);

        let ltr = split_double_spread(DynamicImage::ImageRgb8(raw), ReadingDirection::Ltr);
        assert_eq!(ltr[0].to_luma8().get_pixel(10, 10)[0], 0);
    }
}
