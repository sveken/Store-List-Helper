use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

mod lists;
mod specials;
pub use lists::{List, ListKind, MarkerStyle, TotalColumn, legacy_lists};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub delivery: String,
    pub sample: bool,
    pub stores: Vec<Store>,
    #[serde(default = "legacy_lists")]
    pub lists: Vec<List>,
    pub products: Vec<Product>,
    #[serde(with = "crate::storage::order_rows")]
    pub orders: BTreeMap<(i64, i64), Order>,
    pub imports: crate::import::Imports,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            delivery: String::new(),
            sample: false,
            stores: Vec::new(),
            lists: legacy_lists(),
            products: Vec::new(),
            orders: BTreeMap::new(),
            imports: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Store {
    pub id: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specials_group: Option<String>,
}

impl Store {
    pub fn new(id: i64, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            specials_group: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Product {
    pub id: i64,
    pub name: String,
    #[serde(alias = "group", deserialize_with = "lists::read_memberships")]
    pub lists: Vec<i64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub quantity: u32,
    pub special: bool,
}

impl Workspace {
    pub fn order(&self, store: i64, product: i64) -> Order {
        self.orders
            .get(&(store, product))
            .copied()
            .unwrap_or_default()
    }

    /// Returns (regular, special). An order contributes to exactly one total.
    pub fn totals(&self, product: i64) -> (u64, u64) {
        let mut regular = 0;
        let mut special = 0;
        for (&(_, product_id), order) in &self.orders {
            if product_id == product {
                if order.special {
                    special += u64::from(order.quantity);
                } else {
                    regular += u64::from(order.quantity);
                }
            }
        }
        (regular, special)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.validate_entries()?;
        if !self.specials_to_share().is_empty() {
            return Err(
                "Stores in a specials group disagree about a product’s special status.".into(),
            );
        }
        Ok(())
    }

    fn validate_entries(&self) -> Result<(), String> {
        if self.delivery.chars().count() > 48 {
            return Err("Delivery must be 48 characters or fewer.".into());
        }
        if self.delivery.chars().any(char::is_control) {
            return Err("Delivery cannot contain line breaks or control characters.".into());
        }
        let stores = validate_names(
            self.stores.iter().map(|s| (s.id, s.name.as_str())),
            "Store",
            24,
        )?;
        self.validate_specials_groups()?;
        let products = validate_names(
            self.products.iter().map(|p| (p.id, p.name.as_str())),
            "Product",
            64,
        )?;
        self.validate_lists()?;
        self.imports.validate(&stores, &products)?;
        for (&(store, product), order) in &self.orders {
            if !stores.contains(&store) || !products.contains(&product) {
                return Err("An order refers to a missing store or product.".into());
            }
            if !(1..=9999).contains(&order.quantity) {
                return Err("Order quantities must be between 1 and 9999.".into());
            }
        }
        Ok(())
    }
}

fn validate_names<'a>(
    entries: impl Iterator<Item = (i64, &'a str)>,
    kind: &str,
    limit: usize,
) -> Result<HashSet<i64>, String> {
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for (id, name) in entries {
        if id <= 0 || !ids.insert(id) {
            return Err(format!("{kind} IDs must be positive and unique."));
        }
        validate_name(name, kind, limit)?;
        if !names.insert(name.to_lowercase()) {
            return Err(format!(
                "{kind} names must be unique. “{name}” is already in use."
            ));
        }
    }
    Ok(ids)
}

fn validate_name(name: &str, kind: &str, limit: usize) -> Result<(), String> {
    if name.is_empty() || name != name.trim() {
        return Err(format!(
            "{kind} names cannot be blank or start or end with spaces."
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(format!(
            "{kind} names cannot contain line breaks or control characters."
        ));
    }
    if name.chars().count() > limit {
        return Err(format!("{kind} names must be {limit} characters or fewer."));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
