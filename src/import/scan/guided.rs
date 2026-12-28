//! Grid lines help the user select columns. Only the selected fields are read.
use super::{
    Area, CANCELLED, MAX_LINES, MAX_SIDE, MIN_AUTO_SIDE, MISSING_LABELS, OCR_UNAVAILABLE, Page,
    ParsedOrder, Words, geometry, grid::Cell, native, read_cells, reader, retry_names, save_page,
};
use crate::import::ProductNames;
use image::{GrayImage, imageops};

pub struct Sheet {
    pub image: GrayImage,
    pub x: Vec<u32>,
    pub y: Vec<u32>,
    scale: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub product: Area,
    pub order: Area,
    pub special: Option<Area>,
    pub rows: usize,
}

pub fn prepare(page: &Page, turns: u8) -> Result<Sheet, String> {
    if !super::validate_pages(std::slice::from_ref(page)) {
        return Err("The saved page is invalid.".into());
    }
    let image = page.decode()?;
    let mut upright = match turns {
        0 => image,
        1 => imageops::rotate90(&image),
        2 => imageops::rotate180(&image),
        3 => imageops::rotate270(&image),
        _ => return Err("Invalid page rotation.".into()),
    };
    // Tiny images stay at their original resolution during import. Enlarge
    // only the working copy so the user can still separate narrow cells.
    let (w, h) = upright.dimensions();
    let scale = if w.min(h) < MIN_AUTO_SIDE {
        (MAX_SIDE / w.max(h)).min(4)
    } else {
        1
    };
    if scale > 1 {
        upright = imageops::resize(
            &upright,
            w * scale,
            h * scale,
            imageops::FilterType::Triangle,
        );
    }
    geometry::contrast(&mut upright);
    let corrected = geometry::deskew(&upright);
    let image = corrected.as_ref().unwrap_or(&upright);
    let horizontal = geometry::rules(image, false, 0, image.width(), 34);
    let y = row_guides(&horizontal);
    let mut x = match (y.first(), y.last()) {
        (Some(&top), Some(&bottom)) => geometry::rules(image, true, top, bottom, 50),
        _ => geometry::rules(image, true, 0, image.height(), 34),
    };
    if !(3..=96).contains(&x.len()) {
        x.clear();
    }
    // On an unruled page a few pen marks can suggest a severe, false skew.
    let image = if x.is_empty() && y.is_empty() {
        upright
    } else {
        corrected.unwrap_or(upright)
    };
    Ok(Sheet { image, x, y, scale })
}

// Anchor to a regular run, keeping the actual line positions so fractional
// row spacing cannot accumulate into a whole row of error on a long form.
fn row_guides(lines: &[u32]) -> Vec<u32> {
    let Some((top, pitch, _)) = geometry::row_pitch(lines) else {
        return Vec::new();
    };
    let mut y = vec![top];
    extend(&mut y, lines.iter().copied().filter(|&v| v > top), pitch);
    y.reverse();
    extend(
        &mut y,
        lines.iter().rev().copied().filter(|&v| v < top),
        pitch,
    );
    let first = *y.last().unwrap();
    if let Some(&above) = lines.iter().rev().find(|&&v| v < first)
        && (pitch / 2..2 * pitch).contains(&(first - above))
    {
        // The heading may be taller or shorter than the product rows.
        y.push(above);
    }
    y.reverse();
    y
}

fn extend(y: &mut Vec<u32>, lines: impl Iterator<Item = u32>, pitch: u32) {
    for next in lines {
        let last = *y.last().unwrap();
        let gap = next.abs_diff(last);
        let steps = (gap + pitch / 2) / pitch;
        if steps > 3 {
            break;
        }
        if steps == 0 || gap.abs_diff(steps * pitch) > pitch / 5 {
            continue;
        }
        // Bridge up to two missing dividers between confirmed lines.
        for i in 1..=steps {
            y.push((last * (steps - i) + next * i + steps / 2) / steps);
        }
    }
}

pub fn validate(sheet: &Sheet, blocks: &[Block]) -> Result<(), String> {
    let (w, h) = sheet.image.dimensions();
    if w.max(h) > MAX_SIDE {
        return Err("The page is too large to scan.".into());
    }
    if blocks.is_empty() {
        return Err("Select Product and Order columns.".into());
    }
    let mut selected = Vec::new();
    let mut rows = 0;
    for block in blocks {
        if block.rows == 0 || block.rows > MAX_LINES - rows {
            return Err("Enter at least one row per block and at most 2,000 rows in total.".into());
        }
        rows += block.rows;
        for a in [Some(block.product), Some(block.order), block.special]
            .into_iter()
            .flatten()
        {
            if !a.fits(w, h) {
                return Err("Keep every column inside the page.".into());
            }
            if a.y != block.product.y || a.h != block.product.h {
                return Err("Select the same rows in each column of a block.".into());
            }
            if a.w < 16 || a.h / (block.rows as u32) < 16 {
                return Err(
                    "The cells are too small. Check the column width and row count.".into(),
                );
            }
            if selected.iter().any(|b: &Area| {
                a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
            }) {
                return Err("The selected columns overlap. Use each area only once.".into());
            }
            selected.push(a);
        }
    }
    Ok(())
}

// A drag often ends a few pixels outside both outer lines. Counting every
// line inside that rectangle would add a partial row at each end.
fn nearby_guides(sheet: &Sheet, area: Area) -> Option<&[u32]> {
    if !area.fits(sheet.image.width(), sheet.image.height()) {
        return None;
    }
    let nearest = |edge| {
        sheet
            .y
            .iter()
            .enumerate()
            .min_by_key(|(_, y)| y.abs_diff(edge))
            .map(|(i, _)| i)
    };
    let bottom = area.y + area.h;
    let lines = sheet.y.get(nearest(area.y)?..=nearest(bottom)?)?;
    if lines.len() < 2 || lines.windows(2).any(|p| p[1].saturating_sub(p[0]) < 16) {
        return None;
    }
    let n = lines.len() - 1;
    (lines[0].abs_diff(area.y) <= (lines[1] - lines[0]) / 3
        && lines[n].abs_diff(bottom) <= (lines[n] - lines[n - 1]) / 3
        && area.h / n as u32 >= 16)
        .then_some(lines)
}

pub fn suggested_rows(sheet: &Sheet, area: Area) -> Option<usize> {
    nearby_guides(sheet, area).map(|lines| lines.len() - 1)
}

/// Row edges for the selection overlay and scanner, including both outer edges.
pub fn boundaries(sheet: &Sheet, block: &Block) -> Vec<u32> {
    let area = block.product;
    if !(1..=MAX_LINES).contains(&block.rows)
        || area.h > MAX_SIDE
        || !area.fits(sheet.image.width(), sheet.image.height())
    {
        return Vec::new();
    }
    if let Some(lines) = nearby_guides(sheet, area)
        && lines.len() == block.rows + 1
    {
        let mut y = lines.to_vec();
        y[0] = area.y;
        y[block.rows] = area.y + area.h;
        if y.windows(2).all(|p| p[1].saturating_sub(p[0]) >= 16) {
            return y;
        }
    }
    // A corrected row count overrides the suggested grid.
    let n = block.rows as u32;
    (0..=n).map(|i| area.y + (area.h * i + n / 2) / n).collect()
}

// Follow bowed rules locally, but never snap a freehand edge to a nearby
// pen stroke. Adjacent rows use the same search for their shared boundary.
fn field(sheet: &Sheet, area: Area, top: u32, bottom: u32, pitch: u32) -> Result<Area, String> {
    let horizontal = |y| {
        if !sheet.y.contains(&y) {
            return y;
        }
        geometry::refine(
            &sheet.image,
            false,
            y,
            pitch / 5,
            area.x + 4,
            area.x + area.w - 4,
        )
        .unwrap_or(y)
    };
    let vertical = |x| {
        if !sheet.x.contains(&x) {
            return x;
        }
        let radius = (area.w / 5).min(pitch / 4).min(32);
        geometry::refine(&sheet.image, true, x, radius, top, bottom).unwrap_or(x)
    };
    let x = vertical(area.x);
    let y = horizontal(top);
    let crop = Area {
        x,
        y,
        w: vertical(area.x + area.w).saturating_sub(x),
        h: horizontal(bottom).saturating_sub(y),
    };
    if crop.w < 12 || crop.h < 10 || !crop.fits(sheet.image.width(), sheet.image.height()) {
        return Err("Could not separate the cells. Check the columns and row count.".into());
    }
    Ok(crop)
}

pub(super) fn read_columns(
    sheet: &Sheet,
    blocks: &[Block],
    read: impl Fn(&GrayImage) -> Words,
    cancelled: impl Fn() -> bool,
) -> Result<ParsedOrder, String> {
    validate(sheet, blocks)?;
    let mut cells = Vec::new();
    for (group, block) in blocks.iter().enumerate() {
        let pitch = block.product.h / block.rows as u32;
        for (i, pair) in boundaries(sheet, block).windows(2).enumerate() {
            if cancelled() {
                return Err(CANCELLED.into());
            }
            let crop = |a| field(sheet, a, pair[0], pair[1], pitch);
            cells.push(Cell {
                group,
                row: i + 1,
                product: crop(block.product)?,
                order: crop(block.order)?,
                special: block.special.map(crop).transpose()?,
                size: None,
                code: None,
            });
        }
    }
    let mut result = ParsedOrder::default();
    let incomplete = read_cells(&mut result, &sheet.image, &cells, read, &cancelled)?;
    if result.lines.iter().all(|line| line.blank()) {
        return Err("No marks found in Order. Check the selected columns and row count.".into());
    }
    // Enlargement helps locate marks but cannot restore lost digit detail.
    // Keep those rows for review without proposing a misleading quantity.
    if sheet.scale > 1 {
        let mut tiny = false;
        for (line, cell) in result.lines.iter_mut().zip(&cells) {
            if !line.blank() && cell.order.w.min(cell.order.h) < 16 * sheet.scale {
                line.quantity = 0;
                tiny = true;
            }
        }
        if tiny {
            result.warnings.push("Some cells were too small to read. Check the marked rows and enter their quantities.".into());
        }
    }
    save_page(&mut result, &sheet.image, None)?;
    result.warnings.push(
        "Guided scan estimates. Check row alignment, products, quantities, specials and skipped rows.".into(),
    );
    if blocks.iter().any(|b| b.special.is_none()) {
        result
            .warnings
            .push("Special was not selected for every block. Check the page for specials.".into());
    }
    if incomplete {
        result.warnings.push(MISSING_LABELS.into());
    }
    Ok(result)
}

pub fn rescan(
    sheet: &Sheet,
    blocks: &[Block],
    catalogue: &ProductNames,
    cancelled: impl Fn() -> bool,
) -> Result<ParsedOrder, String> {
    if cancelled() {
        return Err(CANCELLED.into());
    }
    let runtime = native::Runtime::init();
    let ocr = if runtime.is_ok() {
        reader()
    } else {
        Err(OCR_UNAVAILABLE)
    };
    let mut result = read_columns(
        sheet,
        blocks,
        |image| match &ocr {
            Ok(read) => read(image),
            Err(reason) => Err(reason.to_string()),
        },
        &cancelled,
    )?;
    if let Err(reason) = ocr {
        result.warnings.push(reason.into());
    } else if !catalogue.is_empty()
        && let Err(reason) = retry_names(&mut result, catalogue, &cancelled)
    {
        result.warnings.push(format!(
            "Could not finish rereading product names. Check the scan. {reason}"
        ));
    }
    if cancelled() {
        return Err(CANCELLED.into());
    }
    result.validate()?;
    Ok(result)
}
