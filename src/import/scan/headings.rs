use super::{geometry, native::Word};
use image::{GrayImage, Luma, imageops};

#[derive(Clone)]
pub(super) struct Columns {
    pub product: usize,
    pub size: Option<usize>,
    pub code: Option<usize>,
    pub special: Option<usize>,
    pub order: usize,
}

pub(super) enum Header {
    Found(Vec<Columns>),
    Absent,
    Unclear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Title {
    Product,
    Size,
    Code,
    Special,
    Need,
    Order,
    Mixed,
    PossibleNeed,
    PossibleOrder,
    Other,
}

fn titles(
    count: usize,
    mut words: Vec<Word>,
    cell: impl Fn(f32, f32) -> Option<usize>,
) -> Vec<Title> {
    let mut names = vec![String::new(); count];
    words.sort_by(|a, b| a.left.total_cmp(&b.left));
    for word in words {
        let x = word.left + word.width * 0.5;
        let y = word.top + word.height * 0.5;
        if let Some(i) = cell(x, y)
            && let Some(name) = names.get_mut(i)
        {
            name.extend(
                word.text
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .map(|c| c.to_ascii_lowercase()),
            );
        }
    }
    names
        .iter()
        .map(|s| match s.as_str() {
            "product" | "item" | "description" | "name" => Title::Product,
            "size" | "sze" => Title::Size,
            "code" | "sku" => Title::Code,
            "special" | "onspecial" => Title::Special,
            _ if strsim::levenshtein(s, "special") == 1 => Title::Special,
            "need" => Title::Need,
            "order" => Title::Order,
            _ if s.contains("order") || s.contains("need") => Title::Mixed,
            _ if strsim::levenshtein(s, "order") == 1 => Title::PossibleOrder,
            _ if strsim::levenshtein(s, "need") == 1 => Title::PossibleNeed,
            _ => Title::Other,
        })
        .collect()
}

/// Every block needs an explicit Order. Never infer it from numbers, the
/// preceding block, or the position of Need.
fn columns(names: &[Title], expected: Option<usize>) -> Option<Vec<Columns>> {
    use Title::*;
    let count = |title| names.iter().filter(|&&s| s == title).count();
    let orders = count(Order);
    if orders == 0
        || expected.is_some_and(|n| n != orders)
        || names
            .iter()
            .any(|t| matches!(t, Mixed | PossibleNeed | PossibleOrder))
        || [Product, Size, Need, Special, Code]
            .into_iter()
            .any(|t| count(t) > orders)
    {
        return None;
    }
    let mut groups = Vec::new();
    let mut start = 0;
    for (order, &name) in names.iter().enumerate() {
        if name != Order {
            continue;
        }
        let find = |title| (start..order).rev().find(|&i| names[i] == title);
        let size = find(Size);
        let product = find(Product).or_else(|| {
            let i = size?.checked_sub(1)?;
            (i >= start && names[i] == Other).then_some(i)
        })?;
        groups.push(Columns {
            product,
            size,
            order,
            code: find(Code),
            special: find(Special),
        });
        start = order + 1;
    }
    if count(Special) > 0 && groups.iter().any(|c| c.special.is_none()) {
        return None;
    }
    Some(groups)
}

pub(super) fn identify(
    image: &GrayImage,
    x: &[u32],
    top: u32,
    pitch: u32,
    expected: Option<usize>,
    read: &mut impl FnMut(&GrayImage) -> Result<Vec<Word>, String>,
) -> Result<Header, String> {
    let start = top.saturating_sub(pitch / 2);
    let height = (2 * pitch).min(image.height() - start);
    let band = imageops::crop_imm(image, 0, start, image.width(), height).to_image();
    let mut names = titles(x.len() - 1, read(&band)?, |cx, cy| {
        if !(top as f32..(top + pitch) as f32).contains(&(cy + start as f32)) {
            return None;
        }
        x.windows(2)
            .position(|p| (p[0] as f32..p[1] as f32).contains(&cx))
    });
    if let Some(groups) = columns(&names, expected) {
        return Ok(Header::Found(groups));
    }
    if names.contains(&Title::Mixed) {
        return Ok(Header::Unclear);
    }

    let across = (names.len() as u32).min(8);
    let sheet = isolated(image, x, top, pitch, across);
    let retry = titles(names.len(), read(&sheet)?, |x, y| {
        Some(((y as u32 / HEIGHT) * across + x as u32 / WIDTH) as usize)
    });
    // A second pass may confirm a damaged heading, never switch its meaning.
    for (original, second) in names.iter_mut().zip(retry) {
        use Title::*;
        *original = match (*original, second) {
            (Other, t) | (t, Other) => t,
            (PossibleNeed, Need) | (Need, PossibleNeed) => Need,
            (PossibleOrder, Order) | (Order, PossibleOrder) => Order,
            (a, b) if a == b => a,
            _ => return Ok(Header::Unclear),
        };
    }
    Ok(if let Some(groups) = columns(&names, expected) {
        Header::Found(groups)
    } else if names.iter().all(|&n| n == Title::Other) {
        Header::Absent
    } else {
        Header::Unclear
    })
}

const WIDTH: u32 = 320;
const HEIGHT: u32 = 80;

// Keep the retry to one image. Scale the type consistently and leave white
// space around each heading so OCR can't join text across a divider.
fn isolated(image: &GrayImage, x: &[u32], top: u32, pitch: u32, across: u32) -> GrayImage {
    let rows = (x.len() as u32 - 1).div_ceil(across);
    let mut sheet = GrayImage::from_pixel(across * WIDTH, rows * HEIGHT, Luma([255]));
    for (i, pair) in x.windows(2).enumerate() {
        let border = |v| {
            geometry::refine(image, true, v, (pitch / 4).min(12), top, top + pitch).unwrap_or(v)
        };
        let (left, right) = (border(pair[0]) + 4, border(pair[1]).saturating_sub(4));
        if left >= right {
            continue;
        }
        let edge = |y| geometry::refine(image, false, y, pitch / 4, left, right).unwrap_or(y);
        let (t, b) = (edge(top) + 4, edge(top + pitch).saturating_sub(4));
        if b <= t || b > image.height() {
            continue;
        }
        let crop = imageops::crop_imm(image, left, t, right - left, b - t);
        let w = ((right - left) * 40 / (b - t)).clamp(1, WIDTH - 40);
        let mut text = imageops::resize(&*crop, w, 40, imageops::FilterType::Triangle);
        // A blurred rule can still touch the text after cropping.
        for col in 0..w {
            if (0..40)
                .filter(|&row| text.get_pixel(col, row)[0] < 230)
                .count()
                > 33
            {
                for row in 0..40 {
                    text.put_pixel(col, row, Luma([255]));
                }
            }
        }
        let x = i as u32 % across * WIDTH + (WIDTH - w) / 2;
        let y = i as u32 / across * HEIGHT + (HEIGHT - 32) / 2;
        let text = imageops::crop_imm(&text, 0, 4, w, 32);
        imageops::replace(&mut sheet, &*text, x.into(), y.into());
    }
    for sigma in [2.5, 2.0, 2.5] {
        sheet = imageops::unsharpen(&sheet, sigma, 0);
    }
    sheet
}
