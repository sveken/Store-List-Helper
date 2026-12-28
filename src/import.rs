mod email;
mod excel;
mod review;
pub mod scan;

use crate::model::Workspace;
pub use review::{
    Choice, Draft, Imports, Issue, Match, ProductNames, Review, Row, Scope, SuggestionCache,
    product_names,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub name: String,
    // A second reading is only a hint. Saved rules and duplicate detection use the original.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub retry_name: String,
    pub code: String,
    pub size: String,
    pub quantity: u32,
    pub special: bool,
    #[serde(default)]
    pub location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan: Option<scan::Source>,
    // Entered beside a page that could not be read. No OCR value or crop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_page: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedOrder {
    pub lines: Vec<Line>,
    pub warnings: Vec<String>,
    pub pages: Vec<scan::Page>,
}

impl Line {
    pub fn valid(&self, pages: &[scan::Page]) -> bool {
        let source_ok = match (&self.scan, self.manual_page) {
            (Some(source), None) => source.valid(pages) && (!source.empty || self.quantity == 0),
            (None, Some(page)) => {
                // Manual entries stay with the page when a guided scan is accepted.
                pages
                    .get(page)
                    .is_some_and(|p| p.manual_reason.is_some() || p.guided)
                    && self.quantity == 0
                    && !self.special
                    && !self.name.trim().is_empty()
                    && self.retry_name.is_empty()
                    && self.code.is_empty()
                    && self.size.is_empty()
            }
            (None, None) => {
                self.quantity != 0 && !self.name.trim().is_empty() && self.retry_name.is_empty()
            }
            (Some(_), Some(_)) => false,
        };
        self.quantity <= 9999
            && source_ok
            && [
                &self.name,
                &self.retry_name,
                &self.code,
                &self.size,
                &self.location,
            ]
            .iter()
            .all(|s| s.len() <= 512 && !s.chars().any(char::is_control))
    }

    pub fn blank(&self) -> bool {
        self.scan.as_ref().is_some_and(|s| s.empty)
    }
}

#[derive(Debug)]
pub enum Parsed {
    Template(Workspace),
    Order(ParsedOrder),
}

pub fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
pub fn read(path: &Path) -> Result<Parsed, String> {
    read_file(path, |_, _| Ok(()))
}

pub fn read_file(
    path: &Path,
    mut progress: impl FnMut(u32, u32) -> Result<(), String>,
) -> Result<Parsed, String> {
    let meta = path
        .metadata()
        .map_err(|e| format!("Cannot open this file. {e}"))?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return Err("Choose a file up to 16 MB.".into());
    }
    let bytes = || fs::read(path).map_err(|e| format!("Cannot read this file. {e}"));
    let parsed = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "xlsx" | "xlsm" => excel::read(path)?,
        "eml" => Parsed::Order(email::parse_eml(&bytes()?)?),
        "txt" => {
            let content = bytes()?;
            let text = std::str::from_utf8(&content)
                .map_err(|_| "Save the file as UTF-8 text or paste the order.")?;
            return paste(text).map(Parsed::Order);
        }
        "pdf" => Parsed::Order(scan::pdf(&bytes()?, &mut progress)?),
        "png" => Parsed::Order(scan::image(&bytes()?, true)?),
        "jpg" | "jpeg" => Parsed::Order(scan::image(&bytes()?, false)?),
        _ => {
            return Err(
                "Choose Excel (.xlsx, .xlsm), email (.eml), text (.txt), PDF or a PNG/JPEG scan."
                    .into(),
            );
        }
    };
    match &parsed {
        Parsed::Template(data) => data.validate()?,
        Parsed::Order(order) => order.validate()?,
    }
    Ok(parsed)
}

pub const TEXT_LIMIT: usize = 1024 * 1024;

pub fn paste(text: &str) -> Result<ParsedOrder, String> {
    if text.len() > TEXT_LIMIT {
        return Err("Paste up to 1 MB of order text.".into());
    }
    let order = email::parse_text(text.trim_start_matches('\u{feff}'))?;
    order.validate()?;
    Ok(order)
}

pub const MAX_LINES: usize = 2000;

fn valid_line_count(count: usize, pages: &[scan::Page]) -> bool {
    count <= MAX_LINES
        && (count > 0 || (!pages.is_empty() && pages.iter().all(|p| p.manual_reason.is_some())))
}

impl ParsedOrder {
    fn validate(&self) -> Result<(), String> {
        if !valid_line_count(self.lines.len(), &self.pages) {
            return Err("Expected 1 to 2,000 order lines. No changes made.".into());
        }
        if !scan::validate_pages(&self.pages)
            || self.pages.iter().any(|p| p.guided)
            || self
                .lines
                .iter()
                .any(|l| l.manual_page.is_some() || !l.valid(&self.pages))
        {
            return Err("An order line is invalid or too long. Check the source.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
