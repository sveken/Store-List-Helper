//! JSON object keys must be strings. Store the ordered entries as a list instead.
use crate::model::Order;
use serde::{Deserialize, Deserializer, Serializer, de::Error};
use std::collections::BTreeMap;

type Orders = BTreeMap<(i64, i64), Order>;

pub fn serialize<S: Serializer>(orders: &Orders, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(orders)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Orders, D::Error> {
    let rows = Vec::<((i64, i64), Order)>::deserialize(deserializer)?;
    let mut orders = Orders::new();
    for (key, order) in rows {
        if orders.insert(key, order).is_some() {
            return Err(D::Error::custom(
                "Duplicate store and product in saved order.",
            ));
        }
    }
    Ok(orders)
}
