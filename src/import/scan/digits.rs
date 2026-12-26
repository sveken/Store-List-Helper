use super::recognizer;
use image::{GrayImage, Luma, imageops};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    Empty,
    Unclear,
    Estimate(u32),
}

/// Remove grid edges, small specks and strokes bleeding from adjacent rows.
/// Keep the preprocessed image separate from the original shown to the user.
fn foreground(cell: &GrayImage, threshold: u8) -> GrayImage {
    let (w, h) = cell.dimensions();
    let mut ink = GrayImage::from_fn(w, h, |x, y| {
        Luma([u8::from(cell.get_pixel(x, y)[0] < threshold)])
    });
    for y in 0..h {
        if (y < 4 || y + 4 >= h)
            && (0..w).filter(|&x| ink.get_pixel(x, y)[0] != 0).count() as u32 * 5 > w * 4
        {
            for x in 0..w {
                ink.put_pixel(x, y, Luma([0]));
            }
        }
    }
    for x in 0..w {
        if (x < 4 || x + 4 >= w)
            && (0..h).filter(|&y| ink.get_pixel(x, y)[0] != 0).count() as u32 * 5 > h * 4
        {
            for y in 0..h {
                ink.put_pixel(x, y, Luma([0]));
            }
        }
    }

    let mut clean = GrayImage::new(w, h);
    let mut points = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if ink.get_pixel(x, y)[0] == 0 {
                continue;
            }
            points.clear();
            points.push((x, y));
            ink.put_pixel(x, y, Luma([0]));
            let (mut left, mut right, mut top, mut bottom) = (x, x, y, y);
            let mut i = 0;
            while i < points.len() {
                let (a, b) = points[i];
                left = left.min(a);
                right = right.max(a);
                top = top.min(b);
                bottom = bottom.max(b);
                for v in b.saturating_sub(1)..=(b + 1).min(h - 1) {
                    for u in a.saturating_sub(1)..=(a + 1).min(w - 1) {
                        if ink.get_pixel(u, v)[0] != 0 {
                            ink.put_pixel(u, v, Luma([0]));
                            points.push((u, v));
                        }
                    }
                }
                i += 1;
            }
            if points.len() >= (h / 2).max(12) as usize
                && (bottom - top > 3 || right - left > 10)
                && bottom * 100 > h * 28
                && top * 100 < h * 72
                && left + 4 < w
                && right > 3
            {
                for &(a, b) in &points {
                    clean.put_pixel(a, b, Luma([255]));
                }
            }
        }
    }
    clean
}

fn glyphs(image: &GrayImage) -> Vec<GrayImage> {
    let (w, h) = image.dimensions();
    let mut result = Vec::new();
    let (mut start, mut top, mut bottom) = (0, h, 0);
    for x in 0..=w {
        let mut mark = false;
        if x < w {
            for y in 0..h {
                if image.get_pixel(x, y)[0] > 0 {
                    mark = true;
                    top = top.min(y);
                    bottom = bottom.max(y);
                }
            }
        }
        if !mark {
            if x > start {
                result.push(
                    imageops::crop_imm(image, start, top, x - start, bottom - top + 1).to_image(),
                );
            }
            start = x + 1;
            top = h;
            bottom = 0;
        }
    }
    result
}

fn read_at(cell: &GrayImage, threshold: u8) -> Reading {
    let clean = foreground(cell, threshold);
    let digits = glyphs(&clean);
    let h = cell.height();
    // A flat dash (including a broken one) is common on an unrequested line.
    if digits.iter().all(|g| {
        let (width, height) = g.dimensions();
        (height * 5 < 2 * h && width < 15)
            || (height * 100 < 56 * h
                && width * 100 > 195 * height
                && (0..width).all(|x| {
                    (0..height).filter(|&y| g.get_pixel(x, y)[0] > 0).count() as u32 * 3 < h + 4
                }))
    }) {
        return Reading::Empty;
    }
    if digits.len() > 4 {
        return Reading::Unclear;
    }
    let mut quantity = 0;
    for glyph in digits {
        let (width, height) = glyph.dimensions();
        let ink = glyph.pixels().filter(|p| p[0] > 0).count() as u32;
        if height * 100 < h * 43
            || width * 10 > height * 26
            || (width * 10 > height * 7 && (ink * 100 > width * height * 51 || ink * 5 > h * h * 3))
        {
            return Reading::Unclear;
        }
        let (digit, score) = recognizer::predict(&glyph);
        if score < 0.67
            || (digit == 1 && width > height)
            || (digit == 7 && height + 4 >= h)
            || (quantity == 0 && digit == 0)
        {
            return Reading::Unclear;
        }
        quantity = 10 * quantity + digit;
    }
    Reading::Estimate(quantity)
}

pub fn read(cell: &GrayImage) -> Reading {
    let faint = cell.pixels().filter(|p| p[0] < 60).count() < 24;
    let a = read_at(cell, if faint { 205 } else { 170 });
    let b = read_at(cell, if faint { 210 } else { 192 });
    if a == b { a } else { Reading::Unclear }
}
