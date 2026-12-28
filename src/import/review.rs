mod manual;
mod rules;
mod suggestions;
use super::{Line, ParsedOrder, normalized, scan};
use crate::model::{Order, Product, Store, Workspace};
pub use rules::Scope;
use rules::{Alias, Suggestion};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
pub use suggestions::SuggestionCache;

pub type ProductNames = HashMap<String, Option<i64>>;

pub fn product_names(products: &[Product]) -> ProductNames {
    let mut names = ProductNames::new();
    for product in products {
        // Whitespace can collapse two different catalogue entries into one name.
        names
            .entry(normalized(&product.name))
            .and_modify(|id| *id = None)
            .or_insert(Some(product.id));
    }
    names
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Imports {
    pub pending: Vec<Draft>,
    pub aliases: Vec<Alias>,
    // Optional local hints never assign a product.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    suggestions: Vec<Suggestion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub filename: String,
    pub store: Option<i64>,
    pub rows: Vec<Row>,
    pub warnings: Vec<String>,
    pub checked: bool,
    #[serde(default)]
    pub pages: Vec<scan::Page>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    reviewed_pages: BTreeSet<usize>,
    // Older drafts used one store-level checkbox.
    #[serde(default)]
    pub remember: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub source: Line,
    pub quantity: String,
    pub special: bool,
    // An explicit untick overrides an inherited special. An unmarked input does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    special_edited: bool,
    pub choice: Choice,
    #[serde(default)]
    pub scope: Option<Scope>,
    #[serde(default)]
    pub special_verified: bool,
    // Earlier versions only verified the row's own flag. An inherited tick
    // can disappear again without any edits to this row.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    verified_inherited: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Auto,
    Product(i64),
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Exact(i64),
    Saved(i64),
    Chosen(i64),
    Missing,
    Skipped,
}

impl Match {
    pub fn product(self) -> Option<i64> {
        match self {
            Self::Exact(id) | Self::Saved(id) | Self::Chosen(id) => Some(id),
            Self::Missing | Self::Skipped => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Quantity,
    Duplicate,
    Product,
    Special,
    Mapping,
}

pub struct Review {
    pub matches: Vec<Match>,
    pub on_special: Vec<bool>,
    pub suggestions: Vec<Option<i64>>,
    pub issues: Vec<Option<Issue>>,
    pub regular: u64,
    pub special: u64,
    pub skipped: usize,
}

impl Review {
    pub fn todo(&self) -> usize {
        self.issues.iter().flatten().count()
    }
}

impl Draft {
    pub fn scope(&self, row: &Row) -> Scope {
        if !matches!(row.choice, Choice::Product(_))
            || row.source.manual_page.is_some()
            || row.source.name.trim().is_empty()
        {
            return Scope::Once;
        }
        row.scope.unwrap_or(if self.remember {
            Scope::Store
        } else {
            Scope::Once
        })
    }

    pub fn source_count(&self) -> usize {
        self.rows.iter().filter(|r| !r.source.blank()).count()
    }

    pub fn requires_check(&self) -> bool {
        !self.warnings.is_empty() || !self.pages.is_empty()
    }

    pub fn set_store(&mut self, store: Option<i64>) {
        if store != self.store && !self.pages.is_empty() {
            self.checked = false;
        }
        if store != self.store && self.store.is_some() {
            self.remember = false;
            for row in &mut self.rows {
                if row.scope == Some(Scope::Store) {
                    row.scope = Some(Scope::Once);
                }
            }
        }
        self.store = store;
    }

    pub fn verify_pages(&self) -> Result<(), String> {
        for (i, page) in self.pages.iter().enumerate() {
            page.decode().map_err(|error| {
                format!("Cannot verify {} page {}. {error}", self.filename, i + 1)
            })?;
        }
        Ok(())
    }

    pub fn original_total(&self) -> u64 {
        self.rows
            .iter()
            .map(|row| u64::from(row.source.quantity))
            .sum()
    }

    pub fn review(&self, data: &Workspace) -> Review {
        self.review_with(data, None)
    }

    // Only Scan & fix needs spelling suggestions. Queue counts and applying
    // an order depend exclusively on confirmed, exact or saved matches.
    pub fn review_with(&self, data: &Workspace, mut cache: Option<&mut SuggestionCache>) -> Review {
        let names = product_names(&data.products);
        if let Some(cache) = &mut cache {
            cache.refresh(&names);
        }
        let saved: HashMap<_, _> = data
            .imports
            .aliases
            .iter()
            .map(|a| (a.key(), a.product))
            .collect();
        let mut seen = HashSet::new();
        let mut pending_keys = HashMap::new();
        let mut conflicts = HashSet::new();
        let mut duplicates = HashSet::new();
        let shared = self
            .store
            .map(|id| data.shared_specials(id))
            .unwrap_or_default();
        let mut review = Review {
            matches: Vec::with_capacity(self.rows.len()),
            on_special: Vec::with_capacity(self.rows.len()),
            suggestions: Vec::with_capacity(self.rows.len()),
            issues: Vec::with_capacity(self.rows.len()),
            regular: 0,
            special: 0,
            skipped: 0,
        };
        for (index, row) in self.rows.iter().enumerate() {
            let matched = match row.choice {
                Choice::Skip => Match::Skipped,
                Choice::Product(id) => {
                    let scope = self.scope(row);
                    if scope != Scope::Once {
                        let key = (
                            scope == Scope::Store,
                            normalized(&row.source.name),
                            normalized(&row.source.code),
                            normalized(&row.source.size),
                        );
                        if let Some(other) = pending_keys.insert(key, index) {
                            conflicts.extend([other, index]);
                        }
                    }
                    Match::Chosen(id)
                }
                Choice::Auto if row.source.manual_page.is_some() => Match::Missing,
                Choice::Auto => {
                    let name = normalized(&row.source.name);
                    let code = normalized(&row.source.code);
                    let size = normalized(&row.source.size);
                    let lookup =
                        |store| saved.get(&(store, name.as_str(), code.as_str(), size.as_str()));
                    if let Some(&id) = lookup(self.store).or_else(|| lookup(None)) {
                        Match::Saved(id)
                    } else if let Some(Some(id)) = names.get(&name) {
                        Match::Exact(*id)
                    } else {
                        Match::Missing
                    }
                }
            };
            if let Some(id) = matched.product()
                && !seen.insert(id)
            {
                duplicates.insert(id);
            }
            review.matches.push(matched);
        }
        for (index, (row, &matched)) in self.rows.iter().zip(&review.matches).enumerate() {
            let on_special =
                row.on_special(matched.product().is_some_and(|id| shared.contains(&id)));
            review.on_special.push(on_special);
            review.suggestions.push(
                if matched == Match::Missing && row.source.manual_page.is_none() {
                    data.imports
                        .suggestion(&row.source)
                        .or_else(|| cache.as_mut()?.suggest(&row.source))
                        .filter(|id| !seen.contains(id))
                } else {
                    None
                },
            );
            let issue = if matched == Match::Skipped {
                review.skipped += 1;
                None
            } else if let Some(quantity) = row.quantity() {
                if on_special {
                    review.special += u64::from(quantity);
                } else {
                    review.regular += u64::from(quantity);
                }
                match matched.product() {
                    None => Some(Issue::Product),
                    Some(id) if duplicates.contains(&id) => Some(Issue::Duplicate),
                    _ if conflicts.contains(&index) => Some(Issue::Mapping),
                    _ if row.source.scan.as_ref().is_some_and(|s| s.check_special)
                        && !row.verified(on_special) =>
                    {
                        Some(Issue::Special)
                    }
                    _ => None,
                }
            } else {
                Some(Issue::Quantity)
            };
            review.issues.push(issue);
        }
        review
    }

    pub fn ready_for_check(&self, review: &Review) -> bool {
        self.store.is_some()
            && review.todo() == 0
            && review.skipped < self.rows.len()
            && self.pending_manual_pages().next().is_none()
    }

    pub fn can_apply(&self, review: &Review) -> bool {
        self.ready_for_check(review) && (!self.requires_check() || self.checked)
    }

    pub fn suggested_store(&self, data: &Workspace) -> Option<i64> {
        let filename = normalized(&self.filename);
        let mut candidates = data.stores.iter().filter(|store| {
            let name = normalized(&store.name);
            name.chars().count() >= 4
                && filename
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word.starts_with(&name))
        });
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first.id)
    }
}

impl Row {
    fn from_import(source: Line) -> Self {
        Self {
            quantity: if source.quantity == 0 {
                String::new()
            } else {
                source.quantity.to_string()
            },
            special: source.special,
            special_edited: false,
            choice: if source.blank() {
                Choice::Skip
            } else {
                Choice::Auto
            },
            special_verified: false,
            verified_inherited: false,
            scope: None,
            source,
        }
    }

    pub fn on_special(&self, inherited: bool) -> bool {
        // A cleared source tick is also an edit in drafts saved before groups existed.
        self.special || (inherited && !self.special_edited && !self.source.special)
    }

    pub fn set_special(&mut self, value: bool) {
        self.special = value;
        self.special_edited = true;
        self.special_verified = false;
        self.verified_inherited = false;
    }

    pub fn verify_special(&mut self, displayed: bool) {
        self.special_verified = true;
        self.verified_inherited = displayed && !self.special;
    }

    fn verified(&self, displayed: bool) -> bool {
        self.special_verified && (self.special || self.verified_inherited) == displayed
    }

    pub fn quantity(&self) -> Option<u32> {
        let number = self.quantity.trim();
        if !number.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        number.parse().ok().filter(|n| (1..=9999).contains(n))
    }

    // Weak matches remain available through the picker.
    pub fn ranked_products(&self, products: &[Product]) -> Vec<i64> {
        let query = normalized(&self.source.name);
        let retry = normalized(&self.source.retry_name);
        let mut ranked: Vec<_> = products
            .iter()
            .map(|p| {
                let name = normalized(&p.name);
                let mut score = strsim::normalized_levenshtein(&query, &name);
                if !retry.is_empty() {
                    score = score.max(strsim::normalized_levenshtein(&retry, &name));
                }
                (score, p.id)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked.into_iter().map(|(_, id)| id).collect()
    }
}

impl Imports {
    pub(crate) fn for_new_day(&self) -> Self {
        Self {
            pending: Vec::new(),
            aliases: self.aliases.clone(),
            suggestions: self.suggestions.clone(),
        }
    }

    pub fn verify_pages(&self) -> Result<(), String> {
        self.pending.iter().try_for_each(Draft::verify_pages)
    }

    fn queued_page_bytes(&self) -> usize {
        self.pending
            .iter()
            .flat_map(|d| &d.pages)
            .map(scan::Page::bytes)
            .sum()
    }

    pub fn queue(&mut self, filename: String, mut order: ParsedOrder) -> Result<(), String> {
        order.validate()?;
        let size =
            self.queued_page_bytes() + order.pages.iter().map(scan::Page::bytes).sum::<usize>();
        if size > scan::QUEUE_LIMIT {
            return Err("Finish reviewing the waiting scans before adding more pages.".into());
        }
        let mut similar = false;
        for draft in &self.pending {
            // Reimporting the same attachment must not discard manual entries.
            let original = draft
                .rows
                .iter()
                .filter(|row| row.source.manual_page.is_none());
            let same = original.clone().count() == order.lines.len()
                && (!order.lines.is_empty() || draft.pages == order.pages)
                && original.zip(&order.lines).all(|(row, line)| {
                    let a = &row.source;
                    a.name == line.name
                        && a.code == line.code
                        && a.size == line.size
                        && a.quantity == line.quantity
                        && a.special == line.special
                        && a.scan == line.scan
                });
            if same && draft.filename == filename && draft.pages == order.pages {
                return Err("This order is already waiting for review.".into());
            }
            similar |= same || (draft.filename == filename && filename != "Pasted email");
        }
        if similar {
            order
                .warnings
                .push("Similar file already waiting. Check the store and version.".into());
        }
        let rows = order.lines.into_iter().map(Row::from_import).collect();
        self.pending.push(Draft {
            filename,
            store: None,
            rows,
            warnings: order.warnings,
            pages: order.pages,
            reviewed_pages: BTreeSet::new(),
            checked: false,
            remember: false,
        });
        Ok(())
    }

    pub fn clear_store(&mut self, id: i64) {
        self.aliases.retain(|a| a.store != Some(id));
        for draft in &mut self.pending {
            if draft.store == Some(id) {
                draft.set_store(None);
            }
        }
    }

    pub fn clear_product(&mut self, id: i64) {
        self.aliases.retain(|a| a.product != id);
        self.suggestions.retain(|s| s.product != id);
        for draft in &mut self.pending {
            for row in &mut draft.rows {
                if row.choice == Choice::Product(id) {
                    row.choice = Choice::Auto;
                    row.scope = None;
                    if let Some(page) = row.source.manual_page {
                        draft.reviewed_pages.remove(&page);
                        draft.checked = false;
                    }
                }
            }
        }
    }

    pub fn validate(&self, stores: &HashSet<i64>, products: &HashSet<i64>) -> Result<(), String> {
        if self.queued_page_bytes() > scan::QUEUE_LIMIT {
            return Err("Too many scanned pages waiting for review.".into());
        }
        for draft in &self.pending {
            if !super::valid_line_count(draft.rows.len(), &draft.pages)
                || draft.filename.trim().is_empty()
                || !scan::validate_pages(&draft.pages)
                || draft
                    .reviewed_pages
                    .iter()
                    .any(|&index| !draft.is_manual_page(index))
                || draft.store.is_some_and(|s| !stores.contains(&s))
                || draft.rows.iter().any(|row| {
                    !row.source.valid(&draft.pages)
                        || row.quantity.len() > 512
                        || matches!(row.choice, Choice::Product(id) if !products.contains(&id))
                })
            {
                return Err("A pending order has invalid rows, scans or catalogue entries.".into());
            }
        }
        self.validate_matches(stores, products)
    }
}

impl Workspace {
    pub fn store_has_orders(&self, store: i64) -> bool {
        self.orders.keys().any(|&(id, _)| id == store)
    }

    fn reviewed_specials(&self, store: i64) -> Vec<(usize, Vec<bool>)> {
        let Some(group) = Store::group_for(&self.stores, store) else {
            return Vec::new();
        };
        self.imports
            .pending
            .iter()
            .enumerate()
            .filter(|(_, draft)| {
                draft.checked
                    && draft
                        .store
                        .and_then(|id| Store::group_for(&self.stores, id))
                        == Some(group)
            })
            .map(|(i, draft)| (i, draft.review(self).on_special))
            .collect()
    }

    /// Replace only this store's quantities. Shared flags change on apply, never in review.
    pub fn apply_import(&mut self, index: usize, allow_replace: bool) -> Result<i64, String> {
        let draft = self
            .imports
            .pending
            .get(index)
            .ok_or("Select an order to review.")?;
        let review = draft.review(self);
        let store = draft.store.ok_or("Choose a store.")?;
        if !draft.can_apply(&review) {
            return Err("Resolve all issues and review any warnings first.".into());
        }
        if self.store_has_orders(store) && !allow_replace {
            return Err("Confirm replacement of this store’s existing order first.".into());
        }
        self.validate()?;
        draft.verify_pages()?;
        let draft = self.imports.pending.remove(index);
        let checked = self.reviewed_specials(store);
        self.orders.retain(|&(s, _), _| s != store);
        for (index, row) in draft.rows.iter().enumerate() {
            let Some(product) = review.matches[index].product() else {
                continue;
            };
            let quantity = row.quantity().expect("reviewed quantity");
            self.set_order(
                store,
                product,
                Order {
                    quantity,
                    special: review.on_special[index],
                },
            );
            self.imports
                .save_match(&row.source, draft.scope(row), store, product);
        }
        // The source is unchanged, but another scan's reviewed totals may now differ.
        for (i, flags) in checked {
            if self.imports.pending[i].review(self).on_special != flags {
                self.imports.pending[i].checked = false;
            }
        }
        Ok(store)
    }
}
