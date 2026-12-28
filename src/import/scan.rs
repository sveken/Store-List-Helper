mod digits;
mod geometry;
mod grid;
pub mod guided;
mod headings;
mod labels;
mod native;
mod recognizer;
#[cfg(test)]
pub(crate) mod tests;

use super::{Line, MAX_LINES, ParsedOrder, email};
use base64::{Engine, engine::general_purpose::STANDARD};
use digits::Reading;
pub use geometry::Area;
use image::{GrayImage, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder, imageops};
pub use labels::retry_names;
use serde::{Deserialize, Serialize};
use std::io::Cursor;

const MAX_PAGES: usize = 10;
const MAX_SIDE: u32 = 3150;
const MIN_AUTO_SIDE: u32 = 400;
const CANCELLED: &str = "Scan cancelled.";
const MISSING_LABELS: &str =
    "Some labels could not be read. Choose the products and check specials.";
const OCR_UNAVAILABLE: &str =
    "Windows text recognition is unavailable. Check English OCR in Windows language settings.";
pub const QUEUE_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guided: bool,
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
            manual_reason: None,
            guided: false,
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
        page.manual_reason.is_none()
            && valid(self.product)
            && valid(self.order)
            && self.special.is_none_or(valid)
    }
}

pub fn validate_pages(pages: &[Page]) -> bool {
    pages.len() <= MAX_PAGES
        && pages.iter().all(|p| {
            (1..=MAX_SIDE).contains(&p.width)
                && (1..=MAX_SIDE).contains(&p.height)
                && !p.jpeg.is_empty()
                && p.bytes() <= QUEUE_LIMIT
                && !(p.guided && p.manual_reason.is_some())
                && p.manual_reason.as_ref().is_none_or(|reason| {
                    !reason.trim().is_empty()
                        && reason.len() <= 512
                        && !reason.chars().any(char::is_control)
                })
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
    let format = if png {
        ImageFormat::Png
    } else {
        ImageFormat::Jpeg
    };
    let mut image = decode(bytes, format, 10000)?;
    let (w, h) = image.dimensions();
    let small = w.min(h) < MIN_AUTO_SIDE;
    if !small || w.max(h) > MAX_SIDE {
        let scale = MAX_SIDE as f32 / w.max(h) as f32;
        image = imageops::resize(
            &image,
            ((w as f32 * scale) as u32).max(1),
            ((h as f32 * scale) as u32).max(1),
            imageops::FilterType::Triangle,
        );
    }
    let runtime = native::Runtime::init();
    let ocr = if small {
        Err("The image is too small to read the table reliably.")
    } else if runtime.is_err() {
        Err(OCR_UNAVAILABLE)
    } else {
        reader()
    };
    scan(
        1,
        |_| Ok(std::mem::take(&mut image)),
        &mut |_, _| Ok(()),
        ocr,
    )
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
    let (mut order, manual_reason) = match text_order(bytes, count) {
        Ok(None) => return scan(count, |i| pdf.render(i), progress, reader()),
        Ok(Some(order)) => (order, None),
        Err(reason) => (ParsedOrder::default(), Some(reason)),
    };
    for i in 0..count {
        progress(i + 1, count)?;
        save_page(&mut order, &pdf.render(i)?, manual_reason.clone())?;
    }
    Ok(order)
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
    // Individually valid lists with separate totals may be different stores.
    // Keep the pages for review without combining their quantities.
    let mut order = email::parse_text(&pages.join("\n"))
        .map_err(|_| "Could not combine the lists. Check that all pages belong to one store.")?;
    if order.lines.iter().any(|line| !line.valid(&[])) {
        return Err("Could not read the PDF item names reliably.".into());
    }
    order
        .warnings
        .push("Check the extracted lines and quantities against every PDF page.".into());
    Ok(Some(order))
}

fn save_page(
    order: &mut ParsedOrder,
    image: &GrayImage,
    manual_reason: Option<String>,
) -> Result<(), String> {
    let mut page = Page::new(image)?;
    page.manual_reason = manual_reason;
    order.pages.push(page);
    if order.pages.iter().map(Page::bytes).sum::<usize>() > QUEUE_LIMIT {
        return Err("The saved pages would be too large. Use a smaller document.".into());
    }
    Ok(())
}

type Words = Result<Vec<native::Word>, String>;

fn reader() -> Result<impl Fn(&GrayImage) -> Words, &'static str> {
    let ocr = native::PrintedText::english().map_err(|_| OCR_UNAVAILABLE)?;
    Ok(move |image: &GrayImage| {
        ocr.words(image)
            .map_err(|_| "Windows could not read the printed text.".into())
    })
}

// Grid detection and guided selection share all reading and uncertainty rules.
fn read_cells(
    result: &mut ParsedOrder,
    image: &GrayImage,
    cells: &[grid::Cell],
    read: impl Fn(&GrayImage) -> Words,
    cancelled: impl Fn() -> bool,
) -> Result<bool, String> {
    if result.lines.len() + cells.len() > MAX_LINES {
        return Err("More than 2,000 cells found. Import a smaller document.".into());
    }
    let page = result.pages.len();
    let (labels, incomplete) = labels::read(image, cells, read, &cancelled)?;
    for (cell, label) in cells.iter().zip(labels) {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let reading = digits::read(&cell.order.crop(image, 4, 3));
        let quantity = if let Reading::Estimate(n) = reading {
            n
        } else {
            0
        };
        let source = Source {
            page,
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
            cell.row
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
            manual_page: None,
        });
    }
    Ok(incomplete)
}

fn scan(
    count: u32,
    mut render: impl FnMut(u32) -> Result<GrayImage, String>,
    progress: &mut impl FnMut(u32, u32) -> Result<(), String>,
    ocr: Result<impl Fn(&GrayImage) -> Words, &'static str>,
) -> Result<ParsedOrder, String> {
    let mut result = ParsedOrder::default();
    let mut prior = None;
    let mut continued = false;
    let mut estimated_rows = false;
    let mut missing_labels = false;
    for page in 0..count {
        progress(page + 1, count)?;
        let original = render(page)?;
        // Straightening and rotating can clip the margins. Keep the full
        // original until the grid and Order columns have been verified.
        let detected = match &ocr {
            Ok(read) => grid::locate(original.clone(), prior.as_ref(), read).map(|g| (g, read)),
            Err(reason) => Err(reason.to_string()),
        };
        let (grid, read) = match detected {
            Ok(pair) => pair,
            Err(reason) => {
                save_page(&mut result, &original, Some(reason))?;
                prior = None;
                continue;
            }
        };
        missing_labels |= read_cells(&mut result, &grid.image, &grid.cells, read, || false)?;
        save_page(&mut result, &grid.image, None)?;
        continued |= grid.continued;
        estimated_rows |= grid.estimated_rows;
        prior = Some(grid.layout);
    }
    if !result.lines.is_empty() {
        result.warnings.push(
            "Scan estimates only. Check names, quantities, specials and skipped lines.".into(),
        );
    }
    if missing_labels {
        result.warnings.push(MISSING_LABELS.into());
    }
    if continued {
        result
            .warnings
            .push("Continuation uses the previous page’s headings.".into());
    }
    if estimated_rows {
        result.warnings.push("Some row lines were faint or broken. Check that every quantity lines up with the right product.".into());
    }
    Ok(result)
}
