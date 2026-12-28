use super::{
    CANCELLED, ParsedOrder, Words,
    grid::Cell,
    native::{PrintedText, Runtime},
};
use crate::import::{ProductNames, normalized};
use image::{GrayImage, Luma, imageops};

#[derive(Default)]
pub struct Label {
    pub name: String,
    pub size: String,
    pub code: String,
    pub special: bool,
    pub check_special: bool,
}

impl Label {
    fn unreadable(cell: &Cell) -> Self {
        Self {
            check_special: cell.special.is_some(),
            ..Default::default()
        }
    }
}

const FIELDS: usize = 4;
const GAP: u32 = 44;
const HEIGHT: u32 = 68;

/// Read the printed fields together, without the grid or handwriting.
/// Whitespace keeps OCR from joining adjacent cells.
pub fn read(
    image: &GrayImage,
    cells: &[Cell],
    read_words: impl Fn(&GrayImage) -> Words,
    cancelled: impl Fn() -> bool,
) -> Result<(Vec<Label>, bool), String> {
    let mut result = Vec::new();
    let mut incomplete = false;
    for chunk in cells.chunks(48) {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let mut widths = [0u32; FIELDS];
        let rows: Vec<_> = chunk
            .iter()
            .map(|row| {
                let mut fields = [Some(row.product), row.size, row.code, row.special].map(|area| {
                    let crop = area?.crop(image, 4, 3);
                    let scale = (43.0 / crop.height() as f32).min(1.5);
                    let w = ((crop.width() as f32 * scale).round() as u32).clamp(1, 900);
                    let h = ((crop.height() as f32 * scale).round() as u32).max(1);
                    Some(imageops::resize(
                        &crop,
                        w,
                        h,
                        imageops::FilterType::Triangle,
                    ))
                });
                for (width, field) in widths.iter_mut().zip(&mut fields) {
                    if let Some(crop) = field {
                        *width = (*width).max(crop.width());
                    }
                }
                fields
            })
            .collect();
        let mut width = 0;
        let ends = widths.map(|w| {
            width += w + GAP;
            width
        });
        let mut page = GrayImage::from_pixel(width, HEIGHT * rows.len() as u32, Luma([255]));
        for (i, row) in rows.iter().enumerate() {
            for (k, field) in row.iter().enumerate() {
                if let Some(crop) = field {
                    let x = ends[k] - widths[k] - GAP / 2;
                    let y = i as u32 * HEIGHT + (HEIGHT - crop.height()) / 2;
                    imageops::replace(&mut page, crop, x.into(), y.into());
                }
            }
        }
        // The row positions are already known. Keep the Order cells and
        // require a manual product and special check for this batch only.
        let mut words = match read_words(&page) {
            Ok(words) if !words.is_empty() => words,
            _ => {
                incomplete = true;
                result.extend(chunk.iter().map(Label::unreadable));
                continue;
            }
        };
        words.sort_by(|a, b| a.left.total_cmp(&b.left));
        let mut text = vec![[const { String::new() }; FIELDS]; rows.len()];
        for word in words {
            let index = ((word.top + word.height * 0.5) / HEIGHT as f32) as usize;
            let x = word.left + word.width * 0.5;
            if let Some(row) = text.get_mut(index)
                && let Some(k) = ends.iter().position(|&end| x < end as f32)
            {
                if !row[k].is_empty() {
                    row[k].push(' ');
                }
                row[k].push_str(&word.text);
            }
        }
        for (([name, size, code, mark], row), cell) in text.into_iter().zip(rows).zip(chunk) {
            if [&name, &size, &code]
                .iter()
                .any(|field| field.len() > 512 || field.chars().any(char::is_control))
            {
                incomplete = true;
                result.push(Label::unreadable(cell));
                continue;
            }
            let mark = mark.trim().to_ascii_lowercase();
            let special = matches!(mark.as_str(), "yes" | "y" | "1" | "true");
            let ink = row[3]
                .as_ref()
                .is_some_and(|c| c.pixels().filter(|p| p[0] < 140).count() > 65);
            result.push(Label {
                name,
                size,
                code,
                special,
                check_special: !special
                    && !matches!(mark.as_str(), "no" | "n" | "0" | "false")
                    && (ink || !mark.is_empty()),
            });
        }
    }
    Ok((result, incomplete))
}

/// Once the batch's catalogue is known, reread just the unmatched, marked
/// product cells. The review pages are already straightened and in row order.
pub fn retry_names(
    order: &mut ParsedOrder,
    catalogue: &ProductNames,
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let mut cells = order
        .lines
        .iter_mut()
        .filter_map(|line| {
            let scan = line.scan.as_ref()?;
            let name = normalized(&line.name);
            (!scan.empty && !matches!(catalogue.get(&name), Some(Some(_)))).then_some((
                scan,
                name,
                &mut line.retry_name,
            ))
        })
        .peekable();
    if cells.peek().is_none() || cancelled() {
        return Ok(());
    }

    let _runtime = Runtime::init()?;
    let ocr = PrintedText::english()?;
    let mut current = None;
    let mut pixels = GrayImage::default();
    for (scan, original, retry) in cells {
        if cancelled() {
            break;
        }
        if current != Some(scan.page) {
            pixels = order
                .pages
                .get(scan.page)
                .ok_or("Missing scan page.")?
                .decode()?;
            current = Some(scan.page);
        }
        let crop = scan.product.crop(&pixels, 4, 3);
        let words = ocr
            .words(&isolated_label(&crop))
            .map_err(|e| e.to_string())?;
        let text = words
            .into_iter()
            .map(|w| w.text)
            .collect::<Vec<_>>()
            .join(" ");
        if text.len() <= 512 && !text.chars().any(char::is_control) && normalized(&text) != original
        {
            *retry = text;
        }
    }
    Ok(())
}

// Padding isolates the words from nearby rows. A light threshold restores
// faint strokes, but can also join letters, so keep the first reading too.
fn isolated_label(crop: &GrayImage) -> GrayImage {
    const H: u32 = 48;
    let w = ((crop.width() * H + crop.height() / 2) / crop.height()).clamp(1, 900);
    let mut text = imageops::resize(crop, w, H, imageops::FilterType::Triangle);
    for pixel in text.pixels_mut() {
        pixel[0] = if pixel[0] < 210 { 0 } else { 255 };
    }
    let mut image = GrayImage::from_pixel(w + GAP, H + 24, Luma([255]));
    imageops::replace(&mut image, &text, i64::from(GAP / 2), 12);
    image
}
