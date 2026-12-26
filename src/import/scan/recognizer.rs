//! Small, offline, synthetic-stroke classifier. scripts/train-digits.py
//! defines the drawing variations, network dimensions and weight order.
use image::GrayImage;
use std::sync::OnceLock;

const INPUT: usize = 16 * 16;
const HIDDEN: usize = 80;
const LEN: usize = (INPUT + 1) * HIDDEN + (HIDDEN + 1) * 10;

fn weights() -> &'static [f32] {
    static VALUES: OnceLock<Vec<f32>> = OnceLock::new();
    const BYTES: &[u8; LEN * 4] = include_bytes!("../../../assets/digits.bin");
    VALUES.get_or_init(|| {
        BYTES
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect()
    })
}

fn features(ink: &GrayImage) -> [f32; INPUT] {
    // Crop and centre a digit. Cap width to accommodate wide pen strokes.
    let (w, h) = ink.dimensions();
    let width = ((w as f32 / h as f32).min(0.9) * 14.).round().max(1.) as u32;
    let range = |n: u32, size: u32, count: u32| {
        let start = ((n * size + count / 2) / count).min(size - 1);
        let end = ((n + 1) * size + count / 2) / count;
        start..end.max(start + 1)
    };
    let mut input = [0.; INPUT];
    for y in 0..14 {
        for x in 0..width {
            let mut sum = 0;
            let mut count = 0;
            for j in range(y, h, 14) {
                for i in range(x, w, width) {
                    sum += u32::from(ink.get_pixel(i, j)[0]);
                    count += 1;
                }
            }
            input[((y + 1) * 16 + (17 - width) / 2 + x) as usize] =
                sum as f32 / (count * 255) as f32;
        }
    }
    input
}

fn layer<const OUT: usize>(input: &[f32], weights: &[f32]) -> [f32; OUT] {
    let (matrix, bias) = weights.split_at(OUT * input.len());
    std::array::from_fn(|i| {
        let row = &matrix[i * input.len()..];
        bias[i] + input.iter().zip(row).map(|(x, w)| x * w).sum::<f32>()
    })
}

/// The softmax score is a filter for ambiguous shapes, not a calibrated
/// probability of correctness for a new writer.
pub fn predict(ink: &GrayImage) -> (u32, f32) {
    let (first, second) = weights().split_at((INPUT + 1) * HIDDEN);
    let hidden = layer::<HIDDEN>(&features(ink), first).map(|n| n.max(0.));
    let output = layer::<10>(&hidden, second);
    let (digit, &max) = output
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let score = 1. / output.iter().map(|n| (n - max).exp()).sum::<f32>();
    (digit as u32, score)
}
