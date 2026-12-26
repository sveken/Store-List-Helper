use image::{GrayImage, Luma};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Area {
    pub fn fits(self, w: u32, h: u32) -> bool {
        self.w > 0
            && self.h > 0
            && self.w <= w
            && self.h <= h
            && self.x <= w - self.w
            && self.y <= h - self.h
    }

    pub fn crop(self, image: &GrayImage, x: u32, y: u32) -> GrayImage {
        let x = x.min((self.w - 1) / 2);
        let y = y.min((self.h - 1) / 2);
        image::imageops::crop_imm(
            image,
            self.x + x,
            self.y + y,
            self.w - 2 * x,
            self.h - 2 * y,
        )
        .to_image()
    }
}

/// The two sets of rules can lean independently on a sheet fed through a scanner.
/// Find the shear that most strongly concentrates dark pixels into straight lines.
fn slope(image: &GrayImage, vertical: bool) -> f32 {
    let (mut width, mut height) = image.dimensions();
    if vertical {
        std::mem::swap(&mut width, &mut height);
    }
    let mut points = Vec::new();
    for x in (0..width).step_by(9) {
        for y in 0..height {
            let pixel = if vertical {
                image.get_pixel(y, x)
            } else {
                image.get_pixel(x, y)
            };
            if pixel[0] < 125 {
                points.push((x as f32 - width as f32 * 0.5, y as f32));
            }
        }
    }
    let mut profile = vec![0u32; height as usize];
    let mut best = 0;
    let mut score = 0;
    for (span, step) in [(650, 20), (20, 2)] {
        let center = best;
        for n in ((center - span)..=(center + span)).step_by(step) {
            let s = n as f32 / 10000.;
            profile.fill(0);
            for &(x, y) in &points {
                let row = (y - s * x).round() as i32;
                if let Some(bin) = profile.get_mut(row as usize) {
                    *bin += 1;
                }
            }
            let value = profile.iter().map(|&v| u64::from(v).pow(3)).sum();
            if value > score {
                best = n;
                score = value;
            }
        }
    }
    best as f32 / 10000.
}

pub fn straighten(image: GrayImage) -> GrayImage {
    let (w, h) = image.dimensions();
    let horizontal = slope(&image, false);
    let vertical = slope(&image, true);
    if horizontal == 0.0 && vertical == 0.0 {
        return image;
    }
    GrayImage::from_fn(w, h, |x, y| {
        let u = x as f32 + vertical * (y as f32 - h as f32 * 0.5);
        let v = y as f32 + horizontal * (x as f32 - w as f32 * 0.5);
        if u < 0.0 || v < 0.0 || u >= (w - 1) as f32 || v >= (h - 1) as f32 {
            return Luma([255]);
        }
        let mix = |y| {
            let a = f32::from(image.get_pixel(u as u32, y)[0]);
            let b = f32::from(image.get_pixel(u as u32 + 1, y)[0]);
            a + (b - a) * u.fract()
        };
        let a = mix(v as u32);
        Luma([(a + (mix(v as u32 + 1) - a) * v.fract()).round() as u8])
    })
}

fn peaks(counts: &[u32], length: u32) -> Vec<u32> {
    let mut peaks: Vec<(u32, u32)> = Vec::new();
    for (i, &dark) in counts.iter().enumerate() {
        let x = i as u32;
        if dark * 100 < length * 34 {
            continue;
        }
        if let Some(last) = peaks.last_mut()
            && x - last.0 < 16
        {
            if dark > last.1 {
                *last = (x, dark);
            }
            continue;
        }
        peaks.push((x, dark));
    }
    peaks.into_iter().map(|(x, _)| x).collect()
}

pub fn rules(image: &GrayImage) -> (Vec<u32>, Vec<u32>) {
    let (w, h) = image.dimensions();
    let mut horizontal = vec![0; h as usize];
    let mut vertical = vec![0; w as usize];
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel[0] < 145 {
            horizontal[y as usize] += 1;
            vertical[x as usize] += 1;
        }
    }
    (peaks(&horizontal, w), peaks(&vertical, h))
}

/// Find the longest run of evenly spaced horizontal lines.
pub fn row_pitch(lines: &[u32]) -> Option<(u32, u32, usize)> {
    let mut best = None;
    let mut count = 0;
    for (start, pair) in lines.windows(2).enumerate() {
        let seed = pair[1] - pair[0];
        if !(20..=155).contains(&seed) {
            continue;
        }
        let run = lines[start..]
            .windows(2)
            .take_while(|p| (p[1] - p[0]).abs_diff(seed) * 5 <= seed)
            .count();
        if run >= 4 && run > count {
            count = run;
            let pitch = (lines[start + run] - pair[0] + run as u32 / 2) / run as u32;
            best = Some((pair[0], pitch, run));
        }
    }
    best
}

/// Follow a slightly curved grid by searching near the projected rule locally.
pub fn refine(
    image: &GrayImage,
    vertical: bool,
    mid: u32,
    radius: u32,
    from: u32,
    to: u32,
) -> Option<u32> {
    let (mut length, mut span) = image.dimensions();
    if vertical {
        std::mem::swap(&mut span, &mut length);
    }
    let to = to.min(length);
    if from >= to {
        return None;
    }
    let start = mid.saturating_sub(radius);
    let scores: Vec<_> = (start..=(mid + radius).min(span - 1))
        .map(|n| {
            (from..to)
                .filter(|&j| {
                    let pixel = if vertical {
                        image.get_pixel(n, j)
                    } else {
                        image.get_pixel(j, n)
                    };
                    pixel[0] < 155
                })
                .count() as u32
        })
        .collect();
    let max = scores.iter().copied().max()?;
    let mut total = 0;
    let mut count = 0;
    for (i, score) in scores.into_iter().enumerate() {
        if 100 * score > (46 * (to - from)).max(63 * max) {
            total += start + i as u32;
            count += 1;
        }
    }
    (count > 0).then(|| (total + count / 2) / count)
}
