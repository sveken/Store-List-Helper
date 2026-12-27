mod digits;
mod geometry;
mod grid;
mod labels;
mod native;
mod recognizer;
#[cfg(test)]
pub(crate) mod tests;

use super::{Line, ParsedOrder, email};
use base64::{Engine, engine::general_purpose::STANDARD};
use digits::Reading;
pub use geometry::Area;
use image::{GrayImage, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder, imageops};
pub use labels::retry_names;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

const MAX_PAGES: usize = 10;
const MAX_SIDE: u32 = 3150;
pub const QUEUE_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    jpeg: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub page: usize,
    pub product: Area,
    pub order: Area,
    pub special: Option<Area>,
    pub empty: bool,
    pub check_special: bool,
}

impl Page {
    fn new(image: &GrayImage) -> Result<Self, String> {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 82)
            .encode_image(image)
            .map_err(|e| format!("Could not keep the page for review. {e}"))?;
        Ok(Self {
            width: image.width(),
            height: image.height(),
            jpeg: STANDARD.encode(bytes),
        })
    }

    pub fn decode(&self) -> Result<GrayImage, String> {
        let bytes = STANDARD
            .decode(&self.jpeg)
            .map_err(|_| "The saved page is damaged.")?;
        let image = decode(&bytes, ImageFormat::Jpeg, MAX_SIDE)?;
        if image.dimensions() != (self.width, self.height) {
            return Err("The saved page has the wrong dimensions.".into());
        }
        Ok(image)
    }

    pub fn bytes(&self) -> usize {
        self.jpeg.len()
    }
}

impl Source {
    pub fn valid(&self, pages: &[Page]) -> bool {
        let Some(page) = pages.get(self.page) else {
            return false;
        };
        let valid = |a: Area| a.fits(page.width, page.height);
        valid(self.product) && valid(self.order) && self.special.is_none_or(valid)
    }
}

pub fn validate_pages(pages: &[Page]) -> bool {
    pages.len() <= MAX_PAGES
        && pages.iter().all(|p| {
            (1..=MAX_SIDE).contains(&p.width)
                && (1..=MAX_SIDE).contains(&p.height)
                && !p.jpeg.is_empty()
                && p.bytes() <= QUEUE_LIMIT
        })
}

fn decode(bytes: &[u8], format: ImageFormat, max: u32) -> Result<GrayImage, String> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(max);
    limits.max_image_height = Some(max);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|e| format!("Could not decode this image. {e}"))?;
    if image.color().has_alpha() {
        // Transparent PNG backgrounds represent white paper.
        let pixels = image.into_luma_alpha8();
        return Ok(GrayImage::from_fn(
            pixels.width(),
            pixels.height(),
            |x, y| {
                let [gray, alpha] = pixels.get_pixel(x, y).0;
                image::Luma([255 - (((255 - u16::from(gray)) * u16::from(alpha)) / 255) as u8])
            },
        ));
    }
    Ok(image.into_luma8())
}

pub fn image(bytes: &[u8], png: bool) -> Result<ParsedOrder, String> {
    let _runtime = native::Runtime::init()?;
    let format = if png {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    let image = decode(bytes, format, 10000)?;
    let (w, h) = image.dimensions();
    if w.min(h) < 400 {
        return Err("Choose a full-page scan at least 400 pixels on each side.".into());
    }
    let scale = MAX_SIDE as f32 / w.max(h) as f32;
    let mut image = imageops::resize(
        &image,
        (w as f32 * scale) as u32,
        (h as f32 * scale) as u32,
        imageops::FilterType::Triangle,
    );
    scan(1, |_| Ok(std::mem::take(&mut image)), &mut |_, _| Ok(()))
}

pub fn pdf(
    bytes: &[u8],
    progress: &mut impl FnMut(u32, u32) -> Result<(), String>,
) -> Result<ParsedOrder, String> {
    let _runtime = native::Runtime::init()?;
    let pdf = native::Pdf::open(bytes).map_err(|e| {
        format!("Cannot open this PDF. Check for a password or a damaged file. {e}")
    })?;
    let count = pdf
        .count()
        .map_err(|e| format!("Cannot count PDF pages. {e}"))?;
    if !(1..=MAX_PAGES as u32).contains(&count) {
        return Err(format!("Choose a PDF with 1 to {MAX_PAGES} pages."));
    }
    if let Some(mut order) = text_order(bytes, count)? {
        for i in 0..count {
            progress(i + 1, count)?;
            order.pages.push(Page::new(&pdf.render(i)?)?);
            if order.pages.iter().map(Page::bytes).sum::<usize>() > QUEUE_LIMIT {
                return Err("The saved PDF would be too large. Use a smaller document.".into());
            }
        }
        return Ok(order);
    }
    scan(count, |i| pdf.render(i), progress)
}

// Text-only lists have the same explicit "quantity x item" grammar as email.
// A table, a mixed scanned/text order or a page with no items needs the grid reader.
fn text_order(bytes: &[u8], count: u32) -> Result<Option<ParsedOrder>, String> {
    let Ok(Ok(pages)) =
        std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(bytes))
    else {
        return Ok(None);
    };
    if pages.len() != count as usize
        || pages.iter().any(|page| {
            page.len() > 1024 * 1024
                || page
                    .split_whitespace()
                    .any(|s| s.eq_ignore_ascii_case("need"))
                || email::parse_text(page).is_err()
        })
    {
        return Ok(None);
    }
    let mut order = email::parse_text(&pages.join("\n"))?;
    order
        .warnings
        .push("Check the extracted lines and quantities against every PDF page.".into());
    Ok(Some(order))
}

fn scan(
    count: u32,
    mut render: impl FnMut(u32) -> Result<GrayImage, String>,
    progress: &mut impl FnMut(u32, u32) -> Result<(), String>,
) -> Result<ParsedOrder, String> {
    let ocr = native::PrintedText::english()?;
    let mut result = ParsedOrder::default();
    let mut prior = None;
    let mut continued = false;
    for page in 0..count {
        progress(page + 1, count)?;
        let grid = grid::locate(render(page)?, prior.as_ref(), |band| {
            ocr.words(band)
                .map_err(|e| format!("Windows could not read the column headings. {e}"))
        })
        .map_err(|e| format!("Page {}. {e}", page + 1))?;
        if result.lines.len() + grid.cells.len() > 2000 {
            return Err("More than 2,000 cells found. Import a smaller document.".into());
        }
        let labels = labels::read(&grid, &ocr)?;
        for (cell, label) in grid.cells.iter().zip(labels) {
            let reading = digits::read(&cell.order.crop(&grid.image, 4, 3));
            let quantity = if let Reading::Estimate(n) = reading {
                n
            } else {
                0
            };
            let source = Source {
                page: page as usize,
                product: cell.product,
                order: cell.order,
                special: cell.special,
                check_special: label.check_special,
                empty: reading == Reading::Empty,
            };
            let location = format!(
                "Page {} · block {} · row {}",
                page + 1,
                cell.group + 1,
                cell.row + usize::from(grid.continued)
            );
            result.lines.push(Line {
                name: label.name,
                retry_name: String::new(),
                size: label.size,
                code: label.code,
                special: label.special,
                quantity,
                location,
                scan: Some(source),
            });
        }
        result.pages.push(Page::new(&grid.image)?);
        if result.pages.iter().map(Page::bytes).sum::<usize>() > QUEUE_LIMIT {
            return Err("The saved scan would be too large. Use a smaller document.".into());
        }
        continued |= grid.continued;
        prior = Some(grid.layout);
    }
    result
        .warnings
        .push("Scan estimates only. Check names, quantities, specials and skipped lines.".into());
    if continued {
        result
            .warnings
            .push("Continuation uses the previous page’s headings.".into());
    }
    Ok(result)
}
