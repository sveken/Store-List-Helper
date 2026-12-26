use std::{collections::HashSet, fs::File, io::BufReader};

use calamine::{DataType, Xlsx};

use super::{product_names, read_sheet};
use crate::{
    export::snapshot::{Entry, TAB, VERSION},
    model::Workspace,
};

const INVALID: &str = "Invalid Excel catalogue settings. Export a fresh workbook and try again.";
const MISMATCH: &str =
    "The worksheets no longer match the exported catalogue. Export a fresh copy.";

pub(super) fn read(
    book: &mut Xlsx<BufReader<File>>,
    sheets: &[String],
) -> Result<Workspace, String> {
    let setup = read_sheet(book, TAB)?;
    if setup.start() != Some((0, 0))
        || setup.width() != 1
        || setup[(0, 0)].get_string() != Some(VERSION)
    {
        return Err(INVALID.into());
    }
    let mut data = Workspace {
        lists: Vec::new(),
        ..Workspace::default()
    };
    let mut tabs = Vec::new();
    for row in setup.rows().skip(1) {
        let text = row[0].get_string().ok_or(INVALID)?;
        match serde_json::from_str(text).map_err(|_| INVALID)? {
            Entry::Report { tab, list } => {
                // Empty and filtered-out reports have settings but no worksheet.
                if let Some(name) = tab {
                    tabs.push((name, Some(data.lists.len())));
                }
                data.lists.push(list);
            }
            Entry::Store { tab, store } => {
                tabs.push((tab, None));
                data.stores.push(store);
            }
            Entry::Product(product) => data.products.push(product),
        }
    }
    if data.stores.is_empty() || data.products.is_empty() || tabs.len() <= data.stores.len() {
        return Err(INVALID.into());
    }
    data.validate()?;

    // Fail closed on renamed, missing or added tabs and changed products. Values
    // in the quantity columns are never used to reconstruct a catalogue.
    let mut expected: HashSet<_> = sheets.iter().map(String::as_str).collect();
    expected.remove(TAB);
    if expected.len() != tabs.len() || expected.len() + 1 != sheets.len() {
        return Err(MISMATCH.into());
    }
    for (tab, report) in tabs {
        if !expected.remove(tab.as_str()) {
            return Err(MISMATCH.into());
        }
        let sheet = read_sheet(book, &tab)?;
        let names = product_names(&sheet, false)?;
        let products = data
            .products
            .iter()
            .filter(|product| report.is_none_or(|index| data.lists[index].includes(product)));
        if names.is_empty() || names.iter().ne(products.map(|product| &product.name)) {
            return Err(MISMATCH.into());
        }
    }
    Ok(data)
}
