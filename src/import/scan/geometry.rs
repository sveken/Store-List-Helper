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
    for (span, step) in [(1600, 50), (50, 10), (10, 2)] {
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
            // Score a band instead of a single pixel so a curve on one part
            // of the sheet cannot steer the correction for the entire page.
            let value = profile
                .windows(9)
                .map(|band| u64::from(band.iter().sum::<u32>()).pow(3))
                .sum();
            if value > score {
                best = n;
                score = value;
            }
        }
    }
    best as f32 / 10000.
}

// Estimate the paper locally so a shadow doesn't turn empty cells into ink.
// Then stretch faded ink once for the page, leaving ordinary scans alone.
pub(super) fn contrast(image: &mut GrayImage) {
    const TILE: usize = 128;
    let percentile = |sample: &mut [u8], percent| {
        let index = sample.len() * percent / 100;
        *sample.select_nth_unstable(index).1
    };
    let width = image.width() as usize;
    let mut sample = Vec::new();
    for strip in image.as_mut().chunks_mut(width * TILE) {
        for left in (0..width).step_by(TILE) {
            let right = (left + TILE).min(width);
            sample.clear();
            for row in strip.chunks(width).step_by(7) {
                sample.extend(row[left..right].iter().step_by(7).copied());
            }
            let paper = percentile(&mut sample, 90);
            if (96..230).contains(&paper) {
                for row in strip.chunks_mut(width) {
                    for v in &mut row[left..right] {
                        *v = (u16::from(*v) * 255 / u16::from(paper)).min(255) as u8;
                    }
                }
            }
        }
    }
    sample.clear();
    sample.extend(image.as_raw().iter().step_by(31).copied());
    let ink = percentile(&mut sample, 1);
    if !(100..=215).contains(&ink) {
        return;
    }
    let black = u32::from(ink) - (255 - u32::from(ink)) / 3;
    let map: [u8; 256] =
        std::array::from_fn(|i| ((i as u32).saturating_sub(black) * 255 / (255 - black)) as u8);
    for v in image.as_mut() {
        *v = map[*v as usize];
    }
}

pub fn straighten(mut image: GrayImage) -> GrayImage {
    if image.is_empty() {
        return image;
    }
    contrast(&mut image);
    deskew(&image).unwrap_or(image)
}

pub(super) fn deskew(image: &GrayImage) -> Option<GrayImage> {
    let (w, h) = image.dimensions();
    let horizontal = slope(image, false);
    let vertical = slope(image, true);
    if horizontal == 0.0 && vertical == 0.0 {
        return None;
    }
    Some(GrayImage::from_fn(w, h, |x, y| {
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
    }))
}

fn dark(image: &GrayImage, vertical: bool, n: u32, from: u32, to: u32) -> u32 {
    (from..to)
        .filter(|&j| {
            let (x, y) = if vertical { (n, j) } else { (j, n) };
            image.get_pixel(x, y)[0] < 155
        })
        .count() as u32
}

/// A bowed line can be visible end to end without any single pixel column
/// spanning the page. Count short stretches of ruling within a narrow band.
/// Each stretch votes once at most, regardless of the thickness of the ink.
pub fn rules(image: &GrayImage, vertical: bool, from: u32, to: u32, min_percent: u32) -> Vec<u32> {
    const STRIP: u32 = 48;
    const DRIFT: u32 = 7;
    let span = if vertical {
        image.width()
    } else {
        image.height()
    };
    let mut scores = vec![(0, 0); span as usize];
    for start in (from..to).step_by(STRIP as usize) {
        let end = (start + STRIP).min(to);
        let mut covered = 0;
        for n in 0..span {
            let ink = dark(image, vertical, n, start, end);
            if ink * 3 < (end - start) * 2 {
                continue;
            }
            scores[n as usize].1 += ink;
            let left = n.saturating_sub(DRIFT).max(covered);
            covered = (n + DRIFT + 1).min(span);
            for score in &mut scores[left as usize..covered as usize] {
                score.0 += end - start;
            }
        }
    }
    let mut peaks: Vec<u32> = Vec::new();
    let mut last_ink = 0;
    for (i, &(coverage, ink)) in scores.iter().enumerate() {
        if ink == 0 || coverage * 100 < (to - from) * min_percent {
            continue;
        }
        let n = i as u32;
        if let Some(last) = peaks.last_mut()
            && (n - *last < 16 || n - last_ink <= 3)
        {
            if scores[i] > scores[*last as usize] {
                *last = n;
            }
        } else {
            peaks.push(n);
        }
        last_ink = n;
    }
    peaks
}

/// Follow a run in either direction, ignoring stray marks and bridging a
/// single missing rule only when another line confirms the spacing.
fn follow(start: u32, pitch: u32, lines: impl Iterator<Item = u32>) -> (u32, usize, usize) {
    let mut last = start;
    let mut rows = 0;
    let mut hits = 0;
    let mut bridged = false;
    for line in lines {
        let gap = line.abs_diff(last);
        if gap.abs_diff(pitch) * 5 <= pitch {
            rows += 1;
            bridged = false;
        } else if !bridged && gap.abs_diff(2 * pitch) * 5 <= pitch {
            rows += 2;
            bridged = true;
        } else if gap * 5 > 11 * pitch {
            break;
        } else {
            continue;
        }
        last = line;
        hits += 1;
    }
    (last, rows, hits)
}

/// Prefer the run with the most real rules, not the most predictions.
pub fn row_pitch(lines: &[u32]) -> Option<(u32, u32, usize)> {
    let mut best = None;
    let mut count = 0;
    for (start, pair) in lines.windows(2).enumerate() {
        let seed = pair[1] - pair[0];
        if !(20..=155).contains(&seed) {
            continue;
        }
        let (top, before, above) = follow(pair[0], seed, lines[..start].iter().rev().copied());
        let (bottom, after, below) = follow(pair[0], seed, lines[start + 1..].iter().copied());
        let run = before + after;
        if above + below >= 4 && above + below > count {
            count = above + below;
            let pitch = (bottom - top + run as u32 / 2) / run as u32;
            best = Some((top, pitch, run));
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
        .map(|n| dark(image, vertical, n, from, to))
        .collect();
    let max = scores.iter().copied().max()?;
    // Nearby handwriting can also span the row. Centre one continuous
    // stroke rather than averaging the divider and a separate digit.
    let strong = |score: u32| 100 * score > (46 * (to - from)).max(85 * max);
    let peak = (0..scores.len())
        .filter(|&i| strong(scores[i]))
        .min_by_key(|&i| mid.abs_diff(start + i as u32))?;
    let left = scores[..peak]
        .iter()
        .rev()
        .take_while(|&&s| strong(s))
        .count();
    let right = scores[peak + 1..]
        .iter()
        .take_while(|&&s| strong(s))
        .count();
    Some(start + (2 * peak - left + right).div_ceil(2) as u32)
}
