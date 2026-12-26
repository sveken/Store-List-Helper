mod snapshot;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use calamine::{Cell, Data, DataType, Range, Reader, SheetType, Xlsx, open_workbook};

use super::{Line, Parsed, ParsedOrder, normalized};
use crate::model::{List, Product, Store, Workspace, legacy_lists};

pub(super) fn read(path: &Path) -> Result<Parsed, String> {
    // Read saved cell values only. Excel and VBA are never invoked.
    let mut book: Xlsx<_> = open_workbook(path)
        .map_err(|_| "Could not open this file as an unencrypted Excel workbook.")?;
    let sheets: Vec<_> = book
        .sheets_metadata()
        .iter()
        .filter(|s| s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .collect();
    if sheets
        .iter()
        .any(|name| name == crate::export::snapshot::TAB)
    {
        return snapshot::read(&mut book, &sheets).map(Parsed::Template);
    }
    parse(
        sheets
            .into_iter()
            .filter(|name| normalized(name) != "master list")
            .map(|name| {
                let data = read_sheet(&mut book, &name)?;
                Ok((name, data))
            }),
    )
}

fn read_sheet(book: &mut Xlsx<BufReader<File>>, name: &str) -> Result<Range<Data>, String> {
    // A single distant cell can make a sparse sheet enormous when expanded into a grid.
    const MAX_CELLS: u32 = 500_000;
    let error = "Could not read a worksheet. Check the workbook for damage.";
    let mut reader = book.worksheet_cells_reader(name).map_err(|_| error)?;
    let mut cells = Vec::new();
    let (mut height, mut width) = (0, 0);
    while let Some(cell) = reader.next_cell().map_err(|_| error)? {
        if cell.get_value().is_empty() {
            continue;
        }
        let (row, col) = cell.get_position();
        height = height.max(row.saturating_add(1));
        width = width.max(col.saturating_add(1));
        if height.saturating_mul(width) > MAX_CELLS || cells.len() >= MAX_CELLS as usize {
            return Err(
                "Worksheet too large. Remove unused rows and columns and try again.".into(),
            );
        }
        cells.push(Cell::new((row, col), Data::from(cell.get_value().clone())));
    }
    Ok(Range::from_sparse(cells))
}

fn label(cell: &Data, expected: &str) -> bool {
    cell.get_string().is_some_and(|s| normalized(s) == expected)
}

fn packing_name(tab: &str) -> Option<&str> {
    let (name, suffix) = tab.trim().rsplit_once(char::is_whitespace)?;
    suffix.eq_ignore_ascii_case("list").then_some(name.trim())
}

fn parse(
    sheets: impl Iterator<Item = Result<(String, Range<Data>), String>>,
) -> Result<Parsed, String> {
    let mut template = Template::default();
    let mut order = None;
    for sheet in sheets {
        let (name, data) = sheet?;
        let header = data.rows().next().unwrap_or_default();
        let packing = packing_name(&name);
        let quantity = header.get(1).is_some_and(|cell| label(cell, "quantity"));
        let special = header.get(2).is_some_and(|cell| label(cell, "on special"));
        if (quantity && special) || (packing.is_none() && (quantity || special)) {
            template.add_store(&name, &data)?;
        } else if let Some(lines) = order_lines(&data)? {
            if order.replace(lines).is_some() {
                return Err("Multiple order sheets found. Import one order at a time.".into());
            }
        } else if let Some(name) = packing
            && header.first().is_some_and(|cell| label(cell, "product"))
        {
            template.add_packing(name, &data)?;
        }
    }
    if let Some(lines) = order {
        if !template.stores.is_empty() || !template.packing.is_empty() {
            return Err(
                "This workbook mixes catalogue and order sheets. Import them separately.".into(),
            );
        }
        if lines.is_empty() {
            return Err("No positive quantities found in the Order columns.".into());
        }
        return Ok(Parsed::Order(ParsedOrder {
            lines,
            ..ParsedOrder::default()
        }));
    }
    template.finish().map(Parsed::Template)
}

#[derive(Default)]
struct Template {
    stores: Vec<Store>,
    products: Vec<String>,
    packing: Vec<List>,
    memberships: HashMap<String, Vec<i64>>,
}

impl Template {
    fn add_packing(&mut self, name: &str, data: &Range<Data>) -> Result<(), String> {
        if self
            .packing
            .iter()
            .any(|list| normalized(&list.name) == normalized(name))
        {
            return Err("Packing lists must have different names.".into());
        }
        // Match the starter profiles by name even if their tabs were moved.
        let originals = legacy_lists();
        let id = originals
            .iter()
            .find(|list| !list.is_totals() && list.name.eq_ignore_ascii_case(name))
            .map_or((originals.len() + self.packing.len() + 1) as i64, |list| {
                list.id
            });
        let header = data.rows().next().unwrap_or_default();
        let short = header.last().is_some_and(|cell| label(cell, "short"));
        for product in product_names(data, true)? {
            let ids = self.memberships.entry(normalized(&product)).or_default();
            if ids.last() == Some(&id) {
                return Err(format!("Each product may appear only once on {name} List."));
            }
            ids.push(id);
        }
        self.packing.push(List::packing(id, name, short));
        Ok(())
    }

    fn add_store(&mut self, name: &str, data: &Range<Data>) -> Result<(), String> {
        let header = data.rows().next().unwrap_or_default();
        if header.len() < 3 || !label(&header[1], "quantity") || !label(&header[2], "on special") {
            return Err("Store sheets must begin with Product, Quantity and On Special.".into());
        }
        let names = product_names(data, true)?;
        if names.is_empty() {
            return Err("No product names found. Check that formula results were saved.".into());
        }
        let keys: HashSet<_> = names.iter().map(|s| normalized(s)).collect();
        if keys.len() != names.len() {
            return Err("A store sheet contains duplicate product names.".into());
        }
        if self.stores.is_empty() {
            self.products = names;
        } else if self.products.len() != keys.len()
            || self.products.iter().any(|s| !keys.contains(&normalized(s)))
        {
            return Err(
                "Store sheets have different product lists. Check the saved formula results."
                    .into(),
            );
        }
        self.stores.push(Store {
            id: self.stores.len() as i64 + 1,
            name: name.trim().into(),
        });
        Ok(())
    }

    fn finish(mut self) -> Result<Workspace, String> {
        if self.stores.is_empty() {
            return Err(
                "Could not find store sheets or an order form with Need and Order columns.".into(),
            );
        }
        if self.packing.is_empty() {
            return Err("Add a packing sheet named “<name> List” with a Product heading.".into());
        }
        let classic = legacy_lists();
        let originals: Vec<_> = classic
            .iter()
            .filter(|list| !list.is_totals())
            .map(|list| list.id)
            .collect();
        let sources: Vec<_> = self.packing.iter().map(|list| list.id).collect();
        let lists = if sources.len() == originals.len()
            && originals.iter().all(|id| sources.contains(id))
        {
            classic
        } else {
            let id = sources.iter().copied().max().unwrap_or_default() + 1;
            self.packing.insert(0, List::totals(id, "Master", sources));
            self.packing
        };
        let mut workspace = Workspace {
            stores: self.stores,
            lists,
            ..Workspace::default()
        };
        for name in self.products {
            let lists = self.memberships.remove(&normalized(&name)).ok_or(
                "A product is missing from the packing lists. Check the saved formula results.",
            )?;
            workspace.products.push(Product {
                id: workspace.products.len() as i64 + 1,
                name,
                lists,
            });
        }
        if !self.memberships.is_empty() {
            return Err("A list contains a product missing from the store sheets.".into());
        }
        Ok(workspace)
    }
}

fn product_names(sheet: &Range<Data>, skip_headings: bool) -> Result<Vec<String>, String> {
    let header = sheet.rows().next().unwrap_or_default();
    if !header.first().is_some_and(|cell| label(cell, "product")) {
        return Err("Expected a Product heading on the list sheet.".into());
    }
    // A split list repeats the entire header after a blank separator.
    // A store called Product by itself is still a quantity column.
    let gap = header.len() / 2;
    let split = gap >= 2 && header[gap].is_empty() && header[..gap] == header[gap + 1..];
    let mut names = Vec::new();
    for column in std::iter::once(0).chain(split.then_some(gap + 1)) {
        for row in sheet.rows().skip(1) {
            match &row[column] {
                Data::String(_) if skip_headings && label(&row[column], "product") => {}
                Data::String(s) if !s.trim().is_empty() => names.push(s.trim().to_owned()),
                Data::Error(_) => return Err("A product name contains an Excel error.".into()),
                Data::Empty | Data::String(_) => {}
                _ => return Err("Entries under Product must be text.".into()),
            }
        }
    }
    Ok(names)
}

fn order_lines(sheet: &Range<Data>) -> Result<Option<Vec<Line>>, String> {
    for (heading, row) in sheet.rows().enumerate() {
        // The first cell above the names may be blank. Identify each block by its other headings.
        let blocks: Vec<_> = row
            .windows(7)
            .enumerate()
            .filter_map(|(index, cells)| {
                if !label(&cells[1], "size")
                    || !label(&cells[2], "code")
                    || !label(&cells[4], "special")
                {
                    return None;
                }
                if label(&cells[5], "need") && label(&cells[6], "order") {
                    Some((index, index + 6))
                } else if label(&cells[5], "order") && label(&cells[6], "need") {
                    Some((index, index + 5))
                } else {
                    None
                }
            })
            .collect();
        if blocks.is_empty() {
            continue;
        }
        for key in ["size", "code", "special", "need", "order"] {
            if row.iter().filter(|cell| label(cell, key)).count() != blocks.len() {
                return Err("An order block has missing or misplaced column headings.".into());
            }
        }
        let mut lines = Vec::new();
        let (top, left) = sheet.start().unwrap_or_default();
        for (start, order_column) in blocks {
            for (index, row) in sheet.rows().enumerate().skip(heading + 1) {
                match order_line(&row[start..start + 5], &row[order_column]) {
                    Ok(Some(mut line)) => {
                        let mut col = left as usize + order_column + 1;
                        let mut address = String::new();
                        while col > 0 {
                            col -= 1;
                            address.insert(0, (b'A' + (col % 26) as u8) as char);
                            col /= 26;
                        }
                        line.location = format!("{address}{}", top as usize + index + 1);
                        lines.push(line);
                    }
                    Ok(None) => {}
                    Err(message) => {
                        return Err(format!(
                            "Row {}, block starting in column {}. {message}",
                            top as usize + index + 1,
                            left as usize + start + 1
                        ));
                    }
                }
            }
        }
        return Ok(Some(lines));
    }
    Ok(None)
}

fn order_line(cells: &[Data], order: &Data) -> Result<Option<Line>, &'static str> {
    let [name, size, code, _, special] = cells else {
        return Err("Incomplete order block.");
    };
    let quantity = match order {
        Data::Empty => return Ok(None),
        Data::String(s) if s.trim().is_empty() => return Ok(None),
        Data::Int(_) | Data::Float(_) | Data::String(_) => {
            order.to_string().trim().parse::<u32>().ok()
        }
        _ => None,
    }
    .filter(|q| *q <= 9999)
    .ok_or("Order must be a whole number from 0 to 9999.")?;
    if quantity == 0 {
        return Ok(None);
    }
    let name = name
        .get_string()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("A positive order needs a product name.")?;
    let special = match normalized(&special.to_string()).as_str() {
        "yes" | "y" | "1" | "true" => true,
        "" | "no" | "n" | "0" | "false" => false,
        _ => return Err("Use Yes, No or a blank cell for Special."),
    };
    if matches!(size, Data::Error(_)) || matches!(code, Data::Error(_)) {
        return Err("Size or Code contains an Excel error.");
    }
    Ok(Some(Line {
        name: name.into(),
        size: size.to_string().trim().into(),
        code: code.to_string().trim().into(),
        quantity,
        special,
        ..Line::default()
    }))
}

#[cfg(test)]
mod tests;
