use super::{Choice, Draft, Imports, Line, ParsedOrder, Product, Row, Scope, scan};
use crate::import::MAX_LINES;

impl Imports {
    pub fn accept_rescan(
        &mut self,
        file: usize,
        page: usize,
        mut order: ParsedOrder,
    ) -> Result<(), String> {
        let queued_bytes = self.queued_page_bytes();
        let draft = self
            .pending
            .get_mut(file)
            .ok_or("Select an order to review.")?;
        if !draft.is_manual_page(page)
            || draft.pages[page].guided
            || draft.rows.iter().any(|row| {
                row.source
                    .scan
                    .as_ref()
                    .is_some_and(|cell| cell.page == page)
            })
        {
            return Err("Choose a page that still needs manual entry.".into());
        }
        if order.pages.len() != 1 || order.pages[0].manual_reason.is_some() {
            return Err("Expected a scan of one page.".into());
        }
        if draft.rows.len() + order.lines.len() > MAX_LINES {
            return Err("This scan would take the order over 2,000 lines.".into());
        }
        if queued_bytes - draft.pages[page].bytes() + order.pages[0].bytes() > scan::QUEUE_LIMIT {
            return Err("Finish reviewing other scans before adding this page.".into());
        }

        // Check the final labels while the crops still refer to the one-page preview.
        for line in &mut order.lines {
            if let Some(details) = line.location.strip_prefix("Page 1") {
                line.location = format!("Page {}{details}", page + 1);
            }
        }
        order.validate()?;
        if order.lines.iter().all(Line::blank) {
            return Err("No marks found in the selected Order column.".into());
        }
        for line in &mut order.lines {
            let cell = line.scan.as_mut().ok_or("Missing a scanned Order cell.")?;
            cell.page = page;
        }
        let mut replacement = order.pages.remove(0);
        replacement.decode()?;

        // Imported cells stay in page order, before any rows the user entered.
        let at = draft.rows.partition_point(|row| {
            row.source
                .scan
                .as_ref()
                .is_some_and(|cell| cell.page < page)
        });
        draft
            .rows
            .splice(at..at, order.lines.into_iter().map(Row::from_import));
        replacement.guided = true;
        draft.pages[page] = replacement;
        draft.reviewed_pages.remove(&page);
        draft.checked = false;
        for warning in order.warnings {
            if !draft.warnings.contains(&warning) {
                draft.warnings.push(warning);
            }
        }
        Ok(())
    }
}

impl Draft {
    pub fn is_manual_page(&self, index: usize) -> bool {
        self.pages
            .get(index)
            .is_some_and(|p| p.manual_reason.is_some())
    }

    pub fn manual_pages(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.pages.len()).filter(|&page| self.is_manual_page(page))
    }

    pub fn pending_manual_pages(&self) -> impl Iterator<Item = usize> + '_ {
        self.manual_pages()
            .filter(|page| !self.reviewed_pages.contains(page))
    }

    pub fn page_reviewed(&self, page: usize) -> bool {
        self.reviewed_pages.contains(&page)
    }

    pub fn line_edited(&mut self, index: usize) {
        if !self.pages.is_empty() {
            self.checked = false;
        }
        if let Some(page) = self.rows[index].source.manual_page {
            self.reviewed_pages.remove(&page);
        }
    }

    // The page editor and Scan & fix edit the very same rows. Keep unfinished
    // input across restarts and let the normal review check for duplicates.
    pub fn set_manual_item(
        &mut self,
        page: usize,
        product: &Product,
        quantity: String,
        special_change: Option<bool>,
    ) -> Result<(), String> {
        if !self.is_manual_page(page) {
            return Err("Choose a page that needs manual entry.".into());
        }
        let existing = self.rows.iter().position(|row| {
            row.source.manual_page == Some(page) && row.choice == Choice::Product(product.id)
        });
        if quantity.is_empty() {
            if let Some(index) = existing {
                self.rows.remove(index);
            }
        } else if let Some(index) = existing {
            self.rows[index].quantity = quantity;
            if let Some(value) = special_change {
                self.rows[index].set_special(value);
            }
        } else {
            if self.rows.len() >= MAX_LINES {
                return Err("This order has reached the limit of 2,000 lines.".into());
            }
            self.rows.push(Row {
                source: Line {
                    name: product.name.clone(),
                    manual_page: Some(page),
                    ..Line::default()
                },
                quantity,
                special: special_change.unwrap_or(false),
                special_edited: special_change.is_some(),
                choice: Choice::Product(product.id),
                scope: Some(Scope::Once),
                special_verified: false,
                verified_inherited: false,
            });
        }
        self.reviewed_pages.remove(&page);
        self.checked = false;
        Ok(())
    }

    pub fn finish_manual_page(&mut self, page: usize) -> Result<(), String> {
        if !self.is_manual_page(page) {
            return Err("Choose a page that needs manual entry.".into());
        }
        for row in &self.rows {
            if row.source.manual_page == Some(page) && row.choice != Choice::Skip {
                if row.quantity().is_none() {
                    return Err("Enter a whole quantity from 1 to 9999 or clear the field.".into());
                }
                if row.choice == Choice::Auto {
                    return Err("Choose a product in Scan & fix for each unfinished line.".into());
                }
            }
        }
        self.reviewed_pages.insert(page);
        self.checked = false;
        Ok(())
    }
}
