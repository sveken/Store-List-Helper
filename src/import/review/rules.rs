//! Keep local suggestions separate from explicitly saved matches.
use super::{Choice, Imports, Line, normalized};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Suggestion {
    name: String,
    pub(super) product: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[default]
    Once,
    Store,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alias {
    pub store: Option<i64>,
    pub name: String,
    pub code: String,
    pub size: String,
    pub product: i64,
}

impl Alias {
    pub(super) fn key(&self) -> (Option<i64>, &str, &str, &str) {
        (self.store, &self.name, &self.code, &self.size)
    }
}

impl Imports {
    pub fn recheck_scans(&mut self) {
        for draft in &mut self.pending {
            if !draft.pages.is_empty() {
                draft.checked = false;
            }
        }
    }

    pub fn suggestion(&self, line: &Line) -> Option<i64> {
        let name = normalized(&line.name);
        self.suggestions
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.product)
    }

    pub(super) fn save_match(&mut self, source: &Line, scope: Scope, store: i64, product: i64) {
        let scope = match scope {
            Scope::Once => return,
            Scope::Store => Some(store),
            Scope::All => None,
        };
        let alias = Alias {
            store: scope,
            product,
            name: normalized(&source.name),
            code: normalized(&source.code),
            size: normalized(&source.size),
        };
        self.aliases.retain(|a| a.key() != alias.key());
        // A pending scan can change its automatic selection when a rule is added.
        for other in &mut self.pending {
            if other.pages.is_empty() || !other.checked || (scope.is_some() && scope != other.store)
            {
                continue;
            }
            if other.rows.iter().any(|r| {
                r.choice == Choice::Auto
                    && normalized(&r.source.name) == alias.name
                    && normalized(&r.source.code) == alias.code
                    && normalized(&r.source.size) == alias.size
            }) {
                other.checked = false;
            }
        }
        self.aliases.push(alias);
    }

    pub(super) fn validate_matches(
        &self,
        stores: &HashSet<i64>,
        products: &HashSet<i64>,
    ) -> Result<(), String> {
        let mut keys = HashSet::new();
        if self.aliases.iter().any(|a| {
            a.store.is_some_and(|id| !stores.contains(&id))
                || !products.contains(&a.product)
                || a.name.trim().is_empty()
                || !keys.insert(a.key())
                || [&a.name, &a.code, &a.size]
                    .iter()
                    .any(|s| s.len() > 1536 || **s != normalized(s))
        }) || self.suggestions.iter().any(|s| {
            !products.contains(&s.product) || s.name.is_empty() || s.name != normalized(&s.name)
        }) {
            return Err(
                "Saved matches must have unique source details and valid catalogue entries.".into(),
            );
        }
        Ok(())
    }
}
