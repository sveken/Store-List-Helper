use super::{Order, Store, Workspace, validate_name};
use std::collections::{HashMap, HashSet};

impl Store {
    pub const STORE_ONLY: &str = "This store only";

    pub fn group_for(stores: &[Store], store: i64) -> Option<&str> {
        stores
            .iter()
            .find(|s| s.id == store)?
            .specials_group
            .as_deref()
    }
}

fn peers(stores: &[Store], store: i64) -> impl Iterator<Item = i64> + '_ {
    let group = Store::group_for(stores, store);
    stores.iter().filter_map(move |s| {
        (s.id != store && group.is_some() && s.specials_group.as_deref() == group).then_some(s.id)
    })
}

impl Workspace {
    pub(super) fn validate_specials_groups(&self) -> Result<(), String> {
        let mut names = HashMap::new();
        for group in self
            .stores
            .iter()
            .filter_map(|s| s.specials_group.as_deref())
        {
            validate_name(group, "Specials group", 24)?;
            if group.eq_ignore_ascii_case(Store::STORE_ONLY) {
                return Err(format!(
                    "“{group}” is reserved for stores that do not share specials."
                ));
            }
            if let Some(existing) = names.insert(group.to_lowercase(), group)
                && existing != group
            {
                return Err(format!(
                    "Use the same spelling for “{existing}” and “{group}”."
                ));
            }
        }
        Ok(())
    }

    /// An unmarked import or a new quantity inherits from the other stores.
    /// Exclude this store's old order when reviewing a replacement.
    pub fn shared_specials(&self, store: i64) -> HashSet<i64> {
        let mut products = HashSet::new();
        for peer in peers(&self.stores, store) {
            for (&(_, product), order) in self.orders.range((peer, 0)..=(peer, i64::MAX)) {
                if order.special {
                    products.insert(product);
                }
            }
        }
        products
    }

    /// The reviewed flag is explicit. Clearing a quantity never clears a peer's flag.
    pub fn set_order(&mut self, store: i64, product: i64, order: Order) {
        if order.quantity == 0 {
            self.orders.remove(&(store, product));
            return;
        }
        self.orders.insert((store, product), order);
        for peer in peers(&self.stores, store) {
            if let Some(other) = self.orders.get_mut(&(peer, product)) {
                other.special = order.special;
            }
        }
    }

    /// Joining stores combines their existing specials, without inventing orders.
    pub fn specials_to_share(&self) -> Vec<(i64, i64)> {
        let groups: HashMap<_, _> = self
            .stores
            .iter()
            .filter_map(|s| Some((s.id, s.specials_group.as_deref()?)))
            .collect();
        if groups.is_empty() {
            return Vec::new();
        }
        let mut marked = HashSet::new();
        for (&(store, product), order) in &self.orders {
            if order.special
                && let Some(&group) = groups.get(&store)
            {
                marked.insert((group, product));
            }
        }
        self.orders
            .iter()
            .filter_map(|(&(store, product), order)| {
                let group = *groups.get(&store)?;
                (!order.special && marked.contains(&(group, product))).then_some((store, product))
            })
            .collect()
    }

    pub fn prepare_catalogue(&mut self) -> Result<(), String> {
        self.validate_entries()?;
        for key in self.specials_to_share() {
            self.orders.get_mut(&key).unwrap().special = true;
        }
        Ok(())
    }
}
