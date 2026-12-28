use std::collections::HashSet;

use rust_xlsxwriter::{Format, FormatAlign, FormatBorder, Workbook, Worksheet, XlsxError};

use super::snapshot::{self, Entry};
use crate::{
    import::normalized,
    model::{List, ListKind, Product, Store, TotalColumn, Workspace},
    report::{PrintOptions, Selection},
};

const NAVY: u32 = 0x172B3D;
const TEAL: u32 = 0x006961;

pub(super) fn build(data: &Workspace, options: &PrintOptions) -> Result<Vec<u8>, String> {
    data.validate()?;
    let mut book = Workbook::new();
    let error = |e: XlsxError| format!("Could not create the Excel workbook. {e}");
    let mut used = HashSet::from(["History", snapshot::TAB].map(normalized));
    let mut entries = Vec::new();
    let mut products = HashSet::new();
    let mut stores = HashSet::new();
    for list in &data.lists {
        let selection = options.select(data, list);
        let tab = if selection.products.is_empty() || selection.stores.is_empty() {
            None
        } else {
            // Leave room for Product, Short, the header and the totals row.
            if selection.stores.len() > 16_382 || selection.products.len() > 1_048_574 {
                return Err("There are too many stores or products for an Excel worksheet.".into());
            }
            let title = if normalized(&list.name).ends_with(" list") {
                list.name.clone()
            } else {
                format!("{} List", list.name)
            };
            let tab = sheet_name(&title, &mut used);
            report(&mut book, data, list, &tab, &title, &selection, options).map_err(error)?;
            products.extend(selection.products.iter().map(|p| p.id));
            stores.extend(selection.stores.iter().map(|s| s.id));
            Some(tab)
        };
        entries.push(Entry::Report {
            tab,
            list: list.clone(),
        });
    }
    if products.is_empty() {
        return Err("No lists to export. Check the filters or add an order.".into());
    }
    // Keep the same product order on every store tab so this is also a template.
    let rows: Vec<_> = data
        .products
        .iter()
        .filter(|p| products.contains(&p.id))
        .collect();
    for store in data.stores.iter().filter(|s| stores.contains(&s.id)) {
        let tab = sheet_name(&store.name, &mut used);
        let layout = SheetLayout::store(rows.len());
        let labels = TotalColumn::ALL.map(TotalColumn::label);
        let sheet =
            sheet(&mut book, data, &tab, &store.name, &labels, &rows, layout).map_err(error)?;
        split(sheet, data, Some(store), &TotalColumn::ALL, &rows, layout).map_err(error)?;
        entries.push(Entry::Store {
            tab,
            store: store.clone(),
        });
    }
    snapshot::write(
        &mut book,
        entries
            .into_iter()
            .chain(rows.into_iter().cloned().map(Entry::Product)),
    )?;
    book.save_to_buffer().map_err(error)
}

#[derive(Clone, Copy)]
struct SheetLayout {
    rows: usize,
    second_product: Option<u16>,
    pages_wide: u16,
    pages_tall: u16,
    show_totals: bool,
}

impl SheetLayout {
    fn store(rows: usize) -> Self {
        Self {
            rows,
            second_product: None,
            pages_wide: 1,
            pages_tall: 0,
            show_totals: true,
        }
    }

    fn report(
        list: &List,
        options: &PrintOptions,
        selection: &Selection<'_>,
        labels: usize,
    ) -> Self {
        let products = selection.products.len();
        let stores = selection.stores.len();
        let layout = options.layouts.get(list.id);
        let plan = list.pagination(layout, products, stores);
        let pages_wide = stores.div_ceil(plan.stores);
        // Excel can only repeat the leftmost Product column across horizontal breaks.
        // Leave one blank column between blocks when both fit side by side.
        let split = plan.columns == 2 && pages_wide == 1;
        let rows = if split {
            products.div_ceil(2)
        } else {
            products
        };
        Self {
            rows,
            second_product: split.then_some(labels as u16 + 2),
            pages_wide: pages_wide as u16,
            pages_tall: if layout.fit {
                rows.div_ceil(plan.rows) as u16
            } else {
                0
            },
            show_totals: !layout.hide_page_totals,
        }
    }

    fn product_cell(self, index: usize) -> (u32, u16) {
        if let Some(right) = self.second_product
            && index >= self.rows
        {
            return ((index - self.rows + 1) as u32, right);
        }
        ((index + 1) as u32, 0)
    }
}

fn sheet_name(name: &str, used: &mut HashSet<String>) -> String {
    let cleaned = name.replace(['[', ']', ':', '*', '?', '/', '\\'], " ");
    let trim = |c: char| c == '\'' || c.is_whitespace();
    let base = cleaned.trim_matches(trim);
    let base = if base.is_empty() { "Sheet" } else { base };
    let mut suffix = String::new();
    let mut index = 1;
    loop {
        // Excel allows 31 UTF-16 units including any collision suffix.
        let mut stem: String = base.chars().take(31 - suffix.len()).collect();
        while stem.encode_utf16().count() + suffix.len() > 31 {
            stem.pop();
        }
        let candidate = format!("{}{suffix}", stem.trim_end_matches(trim));
        if used.insert(normalized(&candidate)) {
            return candidate;
        }
        index += 1;
        suffix = format!(" ({index})");
    }
}

fn sheet<'a>(
    book: &'a mut Workbook,
    data: &Workspace,
    tab: &str,
    title: &str,
    labels: &[&str],
    products: &[&Product],
    layout: SheetLayout,
) -> Result<&'a mut Worksheet, XlsxError> {
    let sample = if data.sample { "SAMPLE   " } else { "" };
    // Excel uses & in print headers as a control prefix. Escape all user text.
    let title = title.replace('&', "&&");
    let delivery = data.delivery.replace('&', "&&");
    let narrow = layout.second_product.is_some() && labels.len() > 3;
    let (name_width, value_width, row_height) = if narrow {
        (22, 5.5, 20)
    } else if layout.second_product.is_some() {
        (26, 9.0, 20)
    } else if layout.pages_tall > 0 {
        (31, 11.0, if layout.rows > 40 { 16 } else { 20 })
    } else if labels.len() > 3 {
        (31, 11.0, 22)
    } else {
        (42, 14.0, 20)
    };
    // Turn long store names in a narrow grid, keeping the full label on one line.
    let longest = labels.iter().map(|s| s.chars().count()).max().unwrap_or(0);
    let rotate = narrow && longest > 5;
    let heading_height = if rotate {
        12 + 6 * longest
    } else {
        36.max(15 * longest.div_ceil(value_width as usize - 2))
    };
    let sheet = book.add_worksheet();
    sheet
        .set_name(tab)?
        .set_paper_size(9) // A4
        .set_portrait()
        .set_print_fit_to_pages(layout.pages_wide, layout.pages_tall)
        .set_print_center_horizontally(true)
        .set_margins(0.35, 0.35, 0.8, 0.6, 0.25, 0.25)
        .set_header(format!("&L&B{sample}{title}\n&B{delivery}"))
        .set_footer("&RPage &P of &N")
        .set_repeat_rows(0, 0)?
        .set_repeat_columns(0, 0)?
        .set_freeze_panes(1, 1)?
        .set_screen_gridlines(false)
        .set_default_row_height(row_height)
        .set_row_height(0, heading_height as u32)?;
    if let Some(right) = layout.second_product {
        sheet.set_column_width(right - 1, 2)?;
    }
    let heading = Format::new()
        .set_bold()
        .set_font_size(10)
        .set_font_color(0xFFFFFF)
        .set_background_color(NAVY)
        .set_align(FormatAlign::VerticalCenter);
    let centered = heading.clone().set_align(FormatAlign::Center);
    let centered = if rotate {
        centered.set_rotation(60).set_shrink()
    } else {
        centered.set_text_wrap()
    };
    for start in std::iter::once(0).chain(layout.second_product) {
        sheet
            .set_column_width(start, name_width)?
            .set_column_range_width(start + 1, start + labels.len() as u16, value_width)?
            .write_string_with_format(0, start, "Product", &heading)?;
        for (i, label) in labels.iter().enumerate() {
            sheet.write_string_with_format(0, start + i as u16 + 1, *label, &centered)?;
        }
    }
    let product = striped(body().set_shrink());
    for (i, p) in products.iter().enumerate() {
        let (row, col) = layout.product_cell(i);
        sheet.write_string_with_format(row, col, &p.name, &product[row as usize % 2])?;
    }
    Ok(sheet)
}

fn body() -> Format {
    Format::new()
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
        .set_border_color(0xBCCAD4)
}

// Index by worksheet row so both halves of a split list line up. Row 0
// holds the headings, so the first product (row 1) is unshaded.
fn striped(format: Format) -> [Format; 2] {
    [format.clone().set_background_color(0xE1E8EE), format]
}

fn totals(sheet: &mut Worksheet, layout: SheetLayout, values: &[u64]) -> Result<(), XlsxError> {
    if !layout.show_totals {
        return Ok(());
    }
    // Keep both Product columns blank on the totals row for template import.
    let row = layout.rows as u32 + 1;
    let mut style = body()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_background_color(0xDEF4EF)
        .set_shrink();
    if let Some(right) = layout.second_product {
        sheet.merge_range(
            row,
            right - 1,
            row,
            right + values.len() as u16,
            "Total packs for both columns",
            &style,
        )?;
    } else {
        style = style.set_num_format(r#"0" packs""#);
    }
    sheet.write_blank(row, 0, &style)?;
    for (i, value) in values.iter().enumerate() {
        sheet.write_number_with_format(row, i as u16 + 1, *value as f64, &style)?;
    }
    Ok(())
}

fn report(
    book: &mut Workbook,
    data: &Workspace,
    list: &List,
    tab: &str,
    title: &str,
    selection: &Selection<'_>,
    options: &PrintOptions,
) -> Result<(), XlsxError> {
    let mut labels: Vec<_> = if list.is_totals() {
        list.columns().iter().map(|column| column.label()).collect()
    } else {
        selection.stores.iter().map(|s| s.name.as_str()).collect()
    };
    if list.shortage() {
        labels.push("Short");
    }
    let layout = SheetLayout::report(list, options, selection, labels.len());
    let products = &selection.products;
    let sheet = sheet(book, data, tab, title, &labels, products, layout)?;
    match &list.kind {
        ListKind::Totals { columns, .. } => {
            sheet.set_tab_color(TEAL);
            split(sheet, data, None, columns, products, layout)
        }
        ListKind::Packing {
            shortage,
            special_marker,
            marker_style,
        } => {
            let bold = if marker_style.bold { "&B" } else { "" };
            let italic = if marker_style.italic { "&I" } else { "" };
            sheet.set_tab_color(NAVY).set_footer(format!(
                "&L{bold}{italic}{special_marker}{italic}{bold} = on special&RPage &P of &N"
            ));
            grid(
                sheet,
                data,
                selection,
                *shortage,
                special_marker,
                marker_style.highlight,
                layout,
            )
        }
    }
}

// Totals and individual store sheets both split regular and special packs.
fn split(
    sheet: &mut Worksheet,
    data: &Workspace,
    store: Option<&Store>,
    columns: &[TotalColumn],
    products: &[&Product],
    layout: SheetLayout,
) -> Result<(), XlsxError> {
    let number = body().set_align(FormatAlign::Center).set_shrink();
    let total = striped(number.clone().set_bold());
    let number = striped(number);
    let mut sums = vec![0; columns.len()];
    for (i, product) in products.iter().enumerate() {
        let (regular, special) = match store {
            None => data.totals(product.id),
            Some(s) => {
                let order = data.order(s.id, product.id);
                let quantity = u64::from(order.quantity);
                if order.special {
                    (0, quantity)
                } else {
                    (quantity, 0)
                }
            }
        };
        let (row, start) = layout.product_cell(i);
        let stripe = row as usize % 2;
        for (j, column) in columns.iter().enumerate() {
            let value = column.value(regular, special);
            sums[j] += value;
            let style = if *column == TotalColumn::Total {
                &total[stripe]
            } else {
                &number[stripe]
            };
            let col = start + j as u16 + 1;
            if value == 0 {
                sheet.write_blank(row, col, style)?;
            } else {
                sheet.write_number_with_format(row, col, value as f64, style)?;
            }
        }
    }
    totals(sheet, layout, &sums)
}

fn grid(
    sheet: &mut Worksheet,
    data: &Workspace,
    list: &Selection<'_>,
    shortage: bool,
    special_marker: &str,
    highlight: bool,
    layout: SheetLayout,
) -> Result<(), XlsxError> {
    let number = body().set_align(FormatAlign::Center).set_shrink();
    // A numeric cell has one font. Keep quantities numeric and upright.
    let special = number
        .clone()
        .set_num_format(format!(r#"0" {special_marker}""#));
    let special = if highlight {
        let [r, g, b] = crate::report::SPECIAL_YELLOW;
        let yellow = special.set_background_color(u32::from_be_bytes([0, r, g, b]));
        [yellow.clone(), yellow]
    } else {
        striped(special)
    };
    let number = striped(number);
    let mut sums = vec![0; list.stores.len()];
    for (i, product) in list.products.iter().enumerate() {
        let (row, start) = layout.product_cell(i);
        let stripe = row as usize % 2;
        let number = &number[stripe];
        for (j, store) in list.stores.iter().enumerate() {
            let col = start + j as u16 + 1;
            let order = data.order(store.id, product.id);
            sums[j] += u64::from(order.quantity);
            if order.quantity == 0 {
                sheet.write_blank(row, col, number)?;
            } else {
                let style = if order.special {
                    &special[stripe]
                } else {
                    number
                };
                sheet.write_number_with_format(row, col, order.quantity, style)?;
            }
        }
        if shortage {
            sheet.write_blank(row, start + list.stores.len() as u16 + 1, number)?;
        }
    }
    totals(sheet, layout, &sums)
}
