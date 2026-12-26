use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::{List, PrintOptions};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProductColumns {
    #[default]
    Auto,
    One,
    Two,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub fit: bool,
    pub columns: ProductColumns,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            fit: true,
            columns: ProductColumns::Auto,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layouts(BTreeMap<i64, Layout>);

impl Layouts {
    pub fn get(&self, id: i64) -> Layout {
        self.0.get(&id).copied().unwrap_or_default()
    }

    pub fn get_mut(&mut self, id: i64) -> &mut Layout {
        self.0.entry(id).or_default()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pagination {
    pub columns: usize,
    pub rows: usize,
    pub stores: usize,
    pub pages: usize,
}

// At 90 rows the printable body has about 2.6 mm per line. Beyond this,
// keep extra pages rather than letting the rows shrink indefinitely.
const FINE_ROWS: usize = 90;
pub(super) const NORMAL_ROWS: usize = 34;
const NORMAL_STORES: usize = 6;
const WIDE_STORES: usize = 10;

impl List {
    /// Plan the filtered report once, before drawing or exporting its tables.
    pub fn pagination(&self, options: &PrintOptions, products: usize, stores: usize) -> Pagination {
        let layout = options.layouts.get(self.id);
        // Two product blocks give a taller row. A wide store grid benefits
        // from keeping the full page width for its quantity columns.
        let split = match layout.columns {
            ProductColumns::Auto if !layout.fit => false,
            ProductColumns::Auto if self.is_totals() => products > 44,
            ProductColumns::Auto => products > 60 && stores <= NORMAL_STORES,
            ProductColumns::One => false,
            ProductColumns::Two => true,
        };
        let columns = if split && products > 1 { 2 } else { 1 };
        let store_limit = if self.is_totals() {
            stores.max(1)
        } else if layout.fit && columns == 1 {
            WIDE_STORES
        } else {
            NORMAL_STORES
        };
        let per_block = products.div_ceil(columns);
        let rows = if layout.fit {
            // Balance overflow pages so there isn't a nearly empty last sheet.
            per_block
                .div_ceil(per_block.div_ceil(FINE_ROWS).max(1))
                .max(1)
        } else {
            NORMAL_ROWS
        };
        Pagination {
            columns,
            rows,
            stores: store_limit,
            pages: products.div_ceil(columns * rows) * stores.div_ceil(store_limit),
        }
    }
}
