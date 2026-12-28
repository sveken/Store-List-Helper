use super::{Product, Workspace, validate_names};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub id: i64,
    pub name: String,
    pub kind: ListKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ListKind {
    Packing {
        shortage: bool,
        #[serde(default = "default_special_marker")]
        special_marker: String,
        #[serde(default)]
        marker_style: MarkerStyle,
    },
    Totals {
        sources: Vec<i64>,
        columns: Vec<TotalColumn>,
    },
}

fn default_special_marker() -> String {
    "SP".into()
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkerStyle {
    pub bold: bool,
    pub italic: bool,
    #[serde(default)]
    pub highlight: bool,
}

impl Default for MarkerStyle {
    fn default() -> Self {
        Self {
            bold: false,
            italic: true,
            highlight: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TotalColumn {
    Regular,
    Special,
    Total,
}

impl TotalColumn {
    pub const ALL: [Self; 3] = [Self::Regular, Self::Special, Self::Total];

    pub fn label(self) -> &'static str {
        match self {
            Self::Regular => "Quantity",
            Self::Special => "On Special",
            Self::Total => "Total",
        }
    }

    pub fn value(self, regular: u64, special: u64) -> u64 {
        match self {
            Self::Regular => regular,
            Self::Special => special,
            Self::Total => regular + special,
        }
    }
}

impl List {
    pub fn packing(id: i64, name: impl Into<String>, shortage: bool) -> Self {
        Self {
            id,
            name: name.into(),
            kind: ListKind::Packing {
                shortage,
                special_marker: default_special_marker(),
                marker_style: MarkerStyle::default(),
            },
        }
    }

    pub fn totals(id: i64, name: impl Into<String>, sources: Vec<i64>) -> Self {
        Self {
            id,
            name: name.into(),
            kind: ListKind::Totals {
                sources,
                columns: TotalColumn::ALL.to_vec(),
            },
        }
    }

    pub fn is_totals(&self) -> bool {
        matches!(self.kind, ListKind::Totals { .. })
    }

    pub fn shortage(&self) -> bool {
        matches!(self.kind, ListKind::Packing { shortage: true, .. })
    }

    pub fn columns(&self) -> &[TotalColumn] {
        match &self.kind {
            ListKind::Packing { .. } => &[],
            ListKind::Totals { columns, .. } => columns,
        }
    }

    /// Select products once, even when several sources contain the same product.
    pub fn includes(&self, product: &Product) -> bool {
        match &self.kind {
            ListKind::Packing { .. } => product.lists.contains(&self.id),
            ListKind::Totals { sources, .. } => sources.iter().any(|id| product.lists.contains(id)),
        }
    }
}

/// The layout used by the original template and saved days before schema v5.
pub fn legacy_lists() -> Vec<List> {
    vec![
        List::totals(3, "Master", vec![1]),
        List::packing(1, "Inside", false),
        List::packing(2, "Backroom", true),
    ]
}

pub(super) fn read_memberships<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<i64>, D::Error> {
    #[derive(Deserialize)]
    enum Group {
        Inside,
        Backroom,
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Memberships {
        Ids(Vec<i64>),
        Legacy(Group),
    }

    Ok(match Memberships::deserialize(deserializer)? {
        Memberships::Ids(ids) => ids,
        Memberships::Legacy(Group::Inside) => vec![1],
        Memberships::Legacy(Group::Backroom) => vec![2],
    })
}

impl Workspace {
    pub fn list(&self, id: i64) -> Option<&List> {
        self.lists.iter().find(|list| list.id == id)
    }

    pub fn packing_lists(&self) -> impl Iterator<Item = &List> {
        self.lists.iter().filter(|list| !list.is_totals())
    }

    pub fn removal_blocker(&self, id: i64) -> Option<String> {
        let list = self.list(id)?;
        if list.is_totals() {
            return None;
        }
        if self.packing_lists().count() == 1 {
            return Some("Keep at least one packing list.".into());
        }
        let count = self.products.iter().filter(|p| p.lists == [id]).count();
        if count > 0 {
            return Some(format!(
                "Assign the {count} products only on this list to another packing list first."
            ));
        }
        for total in &self.lists {
            if let ListKind::Totals { sources, .. } = &total.kind
                && sources == &[id]
            {
                return Some(format!(
                    "Choose another packing list for “{}” first.",
                    total.name
                ));
            }
        }
        None
    }

    pub fn remove_list(&mut self, id: i64) -> Result<(), String> {
        if let Some(reason) = self.removal_blocker(id) {
            return Err(reason);
        }
        self.lists.retain(|list| list.id != id);
        for list in &mut self.lists {
            if let ListKind::Totals { sources, .. } = &mut list.kind {
                sources.retain(|&source| source != id);
            }
        }
        for product in &mut self.products {
            product.lists.retain(|&list| list != id);
        }
        Ok(())
    }

    pub(super) fn validate_lists(&self) -> Result<(), String> {
        validate_names(
            self.lists.iter().map(|list| (list.id, list.name.as_str())),
            "List",
            40,
        )?;
        let packing: HashSet<_> = self.packing_lists().map(|list| list.id).collect();
        if packing.is_empty() {
            return Err("Keep at least one packing list.".into());
        }
        let check_sources = |ids: &[i64], name: &str| {
            let mut seen = HashSet::new();
            if ids.is_empty() {
                return Err(format!("Choose at least one packing list for “{name}”."));
            }
            for id in ids {
                if !packing.contains(id) || !seen.insert(*id) {
                    return Err(format!(
                        "“{name}” refers to a missing or repeated packing list."
                    ));
                }
            }
            Ok(())
        };
        for list in &self.lists {
            match &list.kind {
                ListKind::Packing { special_marker, .. } => {
                    if !(1..=4).contains(&special_marker.chars().count())
                        || !special_marker
                            .chars()
                            .all(|c| c.is_alphabetic() || "*#!+".contains(c))
                    {
                        return Err(format!(
                            "Use 1–4 letters or the symbols * # ! + for the special marker on “{}”.",
                            list.name
                        ));
                    }
                }
                ListKind::Totals { sources, columns } => {
                    check_sources(sources, &list.name)?;
                    if columns.is_empty()
                        || columns.iter().collect::<HashSet<_>>().len() != columns.len()
                    {
                        return Err(format!(
                            "Choose one or more distinct columns for “{}”.",
                            list.name
                        ));
                    }
                }
            }
        }
        for product in &self.products {
            check_sources(&product.lists, &product.name)?;
        }
        Ok(())
    }
}
