//! Versioned catalogue data for the hidden worksheet. Deliberately exclude
//! quantities, delivery details, import history and all other workspace state.
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};

use crate::model::{List, Product, Store};

pub(crate) const TAB: &str = "_List Manager";
pub(crate) const VERSION: &str = "Store List Helper catalogue v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Entry {
    Report { tab: Option<String>, list: List },
    Store { tab: String, store: Store },
    Product(Product),
}

pub(super) fn write(
    book: &mut Workbook,
    entries: impl Iterator<Item = Entry>,
) -> Result<(), String> {
    let error = |e| format!("Could not save the Excel catalogue. {e}");
    let sheet = book.add_worksheet();
    sheet
        .set_name(TAB)
        .map_err(error)?
        .set_hidden(true)
        .write_string(0, 0, VERSION)
        .map_err(error)?;
    for (i, entry) in entries.enumerate() {
        let value = serde_json::to_string(&entry)
            .map_err(|e| format!("Could not save the list settings. {e}"))?;
        sheet.write_string(i as u32 + 1, 0, value).map_err(error)?;
    }
    Ok(())
}
