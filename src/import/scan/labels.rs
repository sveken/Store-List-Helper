use super::{grid::Grid, native::PrintedText};
use image::{GrayImage, Luma, imageops};

#[derive(Default)]
pub struct Label {
    pub name: String,
    pub size: String,
    pub code: String,
    pub special: bool,
    pub check_special: bool,
}

const FIELDS: usize = 4;
const GAP: u32 = 44;
const HEIGHT: u32 = 68;

/// Read the printed fields together, without the grid or handwriting.
/// Whitespace keeps OCR from joining adjacent cells.
pub fn read(grid: &Grid, ocr: &PrintedText) -> Result<Vec<Label>, String> {
    let mut result = Vec::new();
    for chunk in grid.cells.chunks(48) {
        let mut widths = [0u32; FIELDS];
        let rows: Vec<_> = chunk
            .iter()
            .map(|row| {
                let mut fields = [Some(row.product), row.size, row.code, row.special].map(|area| {
                    let crop = area?.crop(&grid.image, 4, 3);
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
        let mut words = ocr
            .words(&page)
            .map_err(|e| format!("Could not read the product labels. {e}"))?;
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
        for ([name, size, code, mark], row) in text.into_iter().zip(rows) {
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
    Ok(result)
}
