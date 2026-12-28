use super::TextStyle::{Bold, Regular};
use super::{Align, LEFT, Layout, List, Page, Product, Rect, Store, WIDTH, Workspace, store_codes};
use crate::model::{ListKind, TotalColumn};

const TOP: i32 = 297;
const HEAD: i32 = 58;
const BODY: i32 = TOP + HEAD;
const BOTTOM: i32 = 2746;
const GUTTER: i32 = 46;
const ROW: i32 = 66;
const REPEATED_HEAD: i32 = 43;
const TOTAL_GAP: i32 = 11;
const TOTAL_HEAD: i32 = 48;
const HEADER_GRAY: [u8; 3] = [202; 3];
const STRIPE_GRAY: [u8; 3] = [227; 3];

/// Horizontal geometry shared by the header, products, quantities and rules.
struct Grid {
    left: i32,
    width: i32,
    edges: Vec<i32>,
}

impl Grid {
    fn new(left: i32, width: i32, label: i32, count: usize) -> Self {
        let edges = (0..=count)
            .map(|i| left + label + (width - label) * i as i32 / count as i32)
            .collect();
        Self { left, width, edges }
    }

    fn band(&self, y: i32, h: i32) -> Rect {
        Rect {
            x: self.left,
            y,
            w: self.width,
            h,
        }
    }

    fn label(&self, y: i32, h: i32) -> Rect {
        Rect {
            x: self.left + 10,
            y,
            w: self.edges[0] - self.left - 20,
            h,
        }
    }

    fn cell_bounds(&self, i: usize, y: i32, h: i32) -> Rect {
        Rect {
            x: self.edges[i],
            y,
            w: self.edges[i + 1] - self.edges[i],
            h,
        }
    }

    fn cell(&self, i: usize, y: i32, h: i32) -> Rect {
        let bounds = self.cell_bounds(i, y, h);
        Rect {
            x: bounds.x + 4,
            w: bounds.w - 8,
            ..bounds
        }
    }

    fn rules(&self, page: &mut Page, top: i32, bottom: i32) {
        for x in &self.edges[..self.edges.len() - 1] {
            page.fill(
                Rect {
                    x: *x,
                    y: top,
                    w: 2,
                    h: bottom - top,
                },
                [176; 3],
            );
        }
    }

    fn headings(&self, page: &mut Page, labels: &[String], y: i32, height: i32) {
        page.fill(self.band(y, height), HEADER_GRAY);
        page.text(self.label(y, height), "Product", 31, Bold, Align::Left);
        for (i, label) in labels.iter().enumerate() {
            page.text(self.cell(i, y, height), label, 29, Bold, Align::Center);
        }
    }
}

impl Page {
    pub(super) fn table(
        &mut self,
        list: &List,
        data: &Workspace,
        products: &[&Product],
        stores: &[&Store],
        columns: usize,
        layout: Layout,
    ) {
        let split = columns == 2 && products.len() > 1;
        let mut labels = if list.is_totals() {
            list.columns()
                .iter()
                .map(|col| col.label().to_owned())
                .collect()
        } else if split {
            store_codes(stores)
        } else {
            stores.iter().map(|s| s.name.clone()).collect()
        };
        let mut totals = vec![0_u64; labels.len()];
        if list.shortage() {
            labels.push("Short".into());
        }
        let (width, name_width) = if split {
            let w = (WIDTH - GUTTER) / 2;
            (w, (w - labels.len() as i32 * 150).max(412))
        } else {
            (WIDTH, (WIDTH - labels.len() as i32 * 300).max(660))
        };
        let lines = products.len().div_ceil(columns);
        // Keep the store key when a split grid uses abbreviated headings.
        let show_totals = !layout.hide_page_totals;
        let abbreviated = !list.is_totals()
            && labels
                .iter()
                .zip(stores)
                .any(|(code, store)| !code.eq_ignore_ascii_case(&store.name));
        let show_key = split && (show_totals || abbreviated);
        let key_height = if show_key { TOTAL_GAP + TOTAL_HEAD } else { 0 };
        let total_height = if show_totals { ROW } else { 0 };
        let repeat = !list.is_totals() && lines > layout.normal_rows();
        let extra = if repeat { REPEATED_HEAD } else { 0 };
        let available = BOTTOM - BODY - key_height - total_height - extra;
        let row = ROW.min(available / lines as i32);
        let font = (row * 7 / 10).min(37);
        for (side, rows) in products.chunks(lines).enumerate() {
            let left = LEFT + side as i32 * (width + GUTTER);
            let grid = Grid::new(left, width, name_width, labels.len());
            grid.headings(self, &labels, TOP, HEAD);

            let mut y = BODY;
            for (i, product) in rows.iter().enumerate() {
                if repeat && i == lines.div_ceil(2) {
                    grid.headings(self, &labels, y, REPEATED_HEAD);
                    y += REPEATED_HEAD;
                }
                if i % 2 == 1 {
                    self.fill(grid.band(y, row), STRIPE_GRAY);
                }
                self.text(
                    grid.label(y, row),
                    &product.name,
                    font,
                    Regular,
                    Align::Left,
                );
                if let ListKind::Packing {
                    special_marker,
                    marker_style,
                    ..
                } = &list.kind
                {
                    for (j, store) in stores.iter().enumerate() {
                        let order = data.order(store.id, product.id);
                        totals[j] += u64::from(order.quantity);
                        if order.quantity == 0 {
                            continue;
                        }
                        let cell = grid.cell(j, y, row);
                        if order.special {
                            if marker_style.highlight {
                                self.fill(grid.cell_bounds(j, y, row), super::SPECIAL_YELLOW);
                            }
                            self.marked_text(
                                cell,
                                [&format!("{} ", order.quantity), special_marker, ""],
                                font,
                                *marker_style,
                                Align::Center,
                            );
                        } else {
                            self.text(cell, order.quantity, font, Regular, Align::Center);
                        }
                    }
                } else {
                    let (regular, special) = data.totals(product.id);
                    for (j, &column) in list.columns().iter().enumerate() {
                        let value = column.value(regular, special);
                        totals[j] += value;
                        if value > 0 {
                            self.text(
                                grid.cell(j, y, row),
                                value,
                                font,
                                if column == TotalColumn::Total {
                                    Bold
                                } else {
                                    Regular
                                },
                                Align::Center,
                            );
                        }
                    }
                }
                y += row;
                self.fill(grid.band(y - 1, 1), [177; 3]);
            }
            grid.rules(self, TOP, y);
            self.fill(grid.band(TOP, 4), [26; 3]);
            self.fill(grid.band(y - 2, 2), [52; 3]);
            if !split && show_totals {
                self.totals(&grid, y, &totals);
            }
        }

        if show_key {
            if !list.is_totals() {
                labels = labels
                    .iter()
                    .zip(stores)
                    .map(|(code, store)| {
                        if code.eq_ignore_ascii_case(&store.name) {
                            store.name.clone()
                        } else {
                            format!("{code} · {}", store.name)
                        }
                    })
                    .collect();
            }
            let grid = Grid::new(LEFT, WIDTH, 260, labels.len());
            let y = BODY + lines as i32 * row + extra + TOTAL_GAP;
            self.fill(grid.band(y, TOTAL_HEAD), HEADER_GRAY);
            for (i, label) in labels.iter().enumerate() {
                self.text(grid.cell(i, y, TOTAL_HEAD), label, 29, Bold, Align::Center);
            }
            if show_totals {
                self.totals(&grid, y + TOTAL_HEAD, &totals);
            } else {
                self.text(grid.label(y, TOTAL_HEAD), "Stores", 29, Bold, Align::Left);
            }
            grid.rules(self, y, y + TOTAL_HEAD + total_height);
        }
    }

    fn totals(&mut self, grid: &Grid, y: i32, totals: &[u64]) {
        self.text(grid.label(y, ROW), "Page total", 34, Bold, Align::Left);
        for (i, total) in totals.iter().enumerate() {
            self.text(grid.cell(i, y, ROW), total, 36, Bold, Align::Center);
        }
    }
}
