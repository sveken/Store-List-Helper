//! A4 portrait layout in tenths of a millimetre. Both renderers consume the same pages.
mod layout;
mod table;

pub use layout::{Layout, Layouts, Pagination, ProductColumns};

use std::collections::HashSet;

use crate::model::{List, ListKind, MarkerStyle, Product, Store, Workspace};

pub const SPECIAL_YELLOW: [u8; 3] = [255, 239, 102];

#[derive(Clone, Debug)]
pub struct Page {
    pub commands: Vec<Command>,
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub enum TextStyle {
    Regular,
    Bold,
    Marker {
        range: std::ops::Range<usize>,
        style: MarkerStyle,
    },
}

#[derive(Clone, Debug)]
pub enum Command {
    Fill {
        rect: Rect,
        rgb: [u8; 3],
    },
    Text {
        rect: Rect,
        text: String,
        height: i32,
        style: TextStyle,
        align: Align,
        gray: u8,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrintOptions {
    pub hide_unordered_products: bool,
    pub hide_inactive_stores: bool,
    pub layouts: Layouts,
}

/// Filter once per list, before pagination, so every page has the same columns.
/// The workbook uses the same selection as the preview and printer.
pub struct Selection<'a> {
    pub products: Vec<&'a Product>,
    pub stores: Vec<&'a Store>,
}

impl PrintOptions {
    pub fn filtered(&self) -> bool {
        self.hide_unordered_products || self.hide_inactive_stores
    }

    pub fn select<'a>(&self, data: &'a Workspace, list: &List) -> Selection<'a> {
        let mut products: Vec<_> = data.products.iter().filter(|p| list.includes(p)).collect();
        let mut stores: Vec<_> = data.stores.iter().collect();
        if self.hide_unordered_products {
            let ordered: HashSet<_> = data.orders.keys().map(|&(_, product)| product).collect();
            products.retain(|p| ordered.contains(&p.id));
        }
        if self.hide_inactive_stores {
            stores.retain(|s| {
                products
                    .iter()
                    .any(|p| data.orders.contains_key(&(s.id, p.id)))
            });
        }
        Selection { products, stores }
    }
}

const LEFT: i32 = 110;
const WIDTH: i32 = 1880;

/// A key on the page pairs each code with its full store name. If prefixes
/// collide, number the whole set so every code remains short and unique.
fn store_codes(stores: &[&Store]) -> Vec<String> {
    let codes: Vec<String> = stores
        .iter()
        .map(|store| {
            store
                .name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_uppercase)
                .take(4)
                .collect()
        })
        .collect();
    let mut seen = HashSet::new();
    if codes
        .iter()
        .any(|code| code.is_empty() || !seen.insert(code))
    {
        (1..=stores.len()).map(|i| format!("S{i}")).collect()
    } else {
        codes
    }
}

pub struct Report {
    pub pagination: Pagination,
    pub pages: Vec<Page>,
}

impl List {
    fn print_title(&self) -> String {
        if self.name.to_lowercase().ends_with(" list") {
            self.name.clone()
        } else {
            format!("{} list", self.name)
        }
    }

    #[cfg(test)]
    pub fn pages(&self, data: &Workspace, options: &PrintOptions) -> Vec<Page> {
        self.report(data, options).pages
    }

    pub fn report(&self, data: &Workspace, options: &PrintOptions) -> Report {
        let Selection { products, stores } = options.select(data, self);
        let layout = options.layouts.get(self.id);
        let pagination = self.pagination(layout, products.len(), stores.len());
        let mut pages = Vec::with_capacity(pagination.pages);
        for stores in stores.chunks(pagination.stores) {
            for rows in products.chunks(pagination.rows * pagination.columns) {
                let mut page = Page {
                    commands: Vec::new(),
                };
                page.heading(self, data);
                page.table(self, data, rows, stores, pagination.columns, layout);
                page.footer(self, pages.len() + 1, pagination.pages);
                pages.push(page);
            }
        }
        Report { pagination, pages }
    }
}

impl Page {
    fn fill(&mut self, rect: Rect, rgb: [u8; 3]) {
        self.commands.push(Command::Fill { rect, rgb });
    }

    fn line(&mut self, y: i32, h: i32, gray: u8) {
        self.fill(
            Rect {
                x: LEFT,
                y,
                w: WIDTH,
                h,
            },
            [gray; 3],
        );
    }

    fn text(
        &mut self,
        rect: Rect,
        text: impl ToString,
        height: i32,
        style: TextStyle,
        align: Align,
    ) {
        self.commands.push(Command::Text {
            rect,
            text: text.to_string(),
            height,
            style,
            align,
            gray: 24,
        });
    }

    fn marked_text(
        &mut self,
        rect: Rect,
        [before, marker, after]: [&str; 3],
        height: i32,
        style: MarkerStyle,
        align: Align,
    ) {
        let range = before.len()..before.len() + marker.len();
        self.text(
            rect,
            format!("{before}{marker}{after}"),
            height,
            TextStyle::Marker { range, style },
            align,
        );
    }

    fn heading(&mut self, list: &List, data: &Workspace) {
        self.text(
            Rect {
                x: LEFT,
                y: 105,
                w: 850,
                h: 106,
            },
            list.print_title(),
            76,
            TextStyle::Bold,
            Align::Left,
        );
        self.text(
            Rect {
                x: LEFT + 870,
                y: 105,
                w: WIDTH - 870,
                h: 106,
            },
            &data.delivery,
            43,
            TextStyle::Bold,
            Align::Right,
        );
        let subtitle = Rect {
            x: LEFT,
            y: 216,
            w: WIDTH - 340,
            h: 65,
        };
        match &list.kind {
            ListKind::Totals { sources, .. } => {
                let names = sources
                    .iter()
                    .filter_map(|&id| data.list(id))
                    .map(|l| l.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let description = if names.chars().count() <= 50 {
                    format!("{names}   /   All stores combined")
                } else {
                    format!("{} packing lists   /   All stores combined", sources.len())
                };
                self.text(subtitle, description, 32, TextStyle::Regular, Align::Left);
            }
            ListKind::Packing {
                shortage,
                special_marker,
                marker_style,
            } => {
                let note = if *shortage {
                    " = on special   /   Mark shortages in the last column"
                } else {
                    " = on special"
                };
                self.marked_text(
                    subtitle,
                    ["By store   /   ", special_marker, note],
                    32,
                    *marker_style,
                    Align::Left,
                );
            }
        }
        if data.sample {
            self.text(
                Rect {
                    x: LEFT + WIDTH - 335,
                    y: 216,
                    w: 335,
                    h: 65,
                },
                "SAMPLE",
                32,
                TextStyle::Bold,
                Align::Right,
            );
        }
    }

    fn footer(&mut self, list: &List, page: usize, count: usize) {
        self.line(2756, 2, 144);
        self.text(
            Rect {
                x: LEFT,
                y: 2768,
                w: 900,
                h: 74,
            },
            list.print_title(),
            30,
            TextStyle::Regular,
            Align::Left,
        );
        self.text(
            Rect {
                x: LEFT + WIDTH - 500,
                y: 2768,
                w: 500,
                h: 74,
            },
            format!("Page {page} of {count}"),
            30,
            TextStyle::Regular,
            Align::Right,
        );
    }
}

#[cfg(test)]
mod tests;
