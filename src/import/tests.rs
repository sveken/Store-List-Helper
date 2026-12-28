use super::*;
mod manual;
mod matches;
use crate::model::{Order, Product, Store};
use crate::storage::Storage;

fn workspace() -> Workspace {
    Workspace {
        stores: vec![Store::new(1, "East"), Store::new(2, "West")],
        products: vec![
            Product {
                id: 1,
                name: "Small rolls".into(),
                lists: vec![1],
            },
            Product {
                id: 2,
                name: "Large rolls".into(),
                lists: vec![1],
            },
        ],
        ..Workspace::default()
    }
}

fn queue(data: &mut Workspace, text: &str) -> Result<(), String> {
    let order = paste(text)?;
    data.imports.queue("Eastside.txt".into(), order)
}

#[test]
fn shared_specials_follow_the_selected_store_and_product_until_explicitly_cleared() {
    let mut data = workspace();
    data.stores.push(Store::new(3, "Station"));
    for store in &mut data.stores[..2] {
        store.specials_group = Some("Local".into());
    }
    data.set_order(
        1,
        1,
        Order {
            quantity: 5,
            special: true,
        },
    );
    data.set_order(
        1,
        2,
        Order {
            quantity: 6,
            special: false,
        },
    );
    let original = data.orders.clone();
    queue(&mut data, "3 x Small rolls\n4 x Large rolls").unwrap();
    data.imports.pending[0].set_store(Some(3));
    assert_eq!(data.imports.pending[0].review(&data).special, 0);
    data.imports.pending[0].set_store(Some(2));
    let review = data.imports.pending[0].review(&data);
    assert_eq!((review.regular, review.special), (4, 3));
    assert!(!data.imports.pending[0].rows[0].source.special);
    data.imports.pending[0].rows[0].choice = Choice::Product(2);
    assert_eq!(data.imports.pending[0].review(&data).special, 0);
    data.imports.pending[0].rows[1].set_special(true);
    assert!(data.apply_import(0, false).is_err());
    assert_eq!(data.orders, original);
    data.imports.pending[0].rows[0].choice = Choice::Auto;
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(1), (0, 8));
    assert_eq!(data.totals(2), (0, 10));

    queue(&mut data, "7 x Small rolls\n9 x Large rolls").unwrap();
    let draft = &mut data.imports.pending[0];
    draft.set_store(Some(2));
    draft.rows[0].set_special(false);
    draft.rows[1].choice = Choice::Skip;
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    db.save(&data).unwrap();
    let mut data = db.load().unwrap().unwrap();
    assert_eq!(data.imports.pending[0].review(&data).regular, 7);
    assert!(data.apply_import(0, false).is_err());
    assert_eq!(data.totals(1), (0, 8));
    data.apply_import(0, true).unwrap();
    assert_eq!(data.totals(1), (12, 0));
    assert_eq!(data.totals(2), (0, 6));
    assert!(!data.store_has_orders(3));
}

#[test]
fn existing_draft_with_an_unticked_source_special_keeps_the_correction_after_grouping() {
    let mut data = workspace();
    data.imports = serde_json::from_str(
        r#"{
        "pending": [{
            "filename":"West.xlsx", "store":2, "warnings":[], "checked":false,
            "rows":[{
                "source":{"name":"Small rolls","code":"","size":"","quantity":3,"special":true},
                "choice":"Auto", "quantity":"3", "special":false
            }]
        }]
    }"#,
    )
    .unwrap();
    data.set_order(
        1,
        1,
        Order {
            quantity: 5,
            special: true,
        },
    );
    for store in &mut data.stores {
        store.specials_group = Some("Local".into());
    }
    data.prepare_catalogue().unwrap();
    assert_eq!(data.imports.pending[0].review(&data).regular, 3);
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(1), (8, 0));
    assert_eq!(data.order(1, 1).quantity, 5);
}

#[test]
fn store_hints_and_similar_names_require_an_explicit_choice() {
    let mut data = workspace();
    let text = "3 x SMALL   rolls\n2 x Large roll";
    queue(&mut data, text).unwrap();
    assert!(queue(&mut data, text).is_err());
    let draft = &data.imports.pending[0];
    assert_eq!(draft.store, None);
    assert_eq!(draft.suggested_store(&data), Some(1));
    assert_eq!(draft.rows[1].ranked_products(&data.products)[0], 2);
    let review = draft.review(&data);
    assert_eq!(review.matches, [Match::Exact(1), Match::Missing]);
    assert!(!draft.can_apply(&review));
    data.imports.pending[0].store = Some(1);
    assert!(data.apply_import(0, false).is_err());
    assert!(data.orders.is_empty());
    assert_eq!(data.imports.pending.len(), 1);
}

#[test]
fn conflicts_invalid_quantities_and_unchecked_warnings_never_overwrite_orders() {
    let mut data = workspace();
    data.set_order(
        1,
        2,
        Order {
            quantity: 5,
            special: false,
        },
    );
    data.set_order(
        2,
        1,
        Order {
            quantity: 9,
            special: false,
        },
    );
    let original = data.orders.clone();
    queue(
        &mut data,
        "3 x Small rolls\n1 x Small rolls\nTotal: 2 lines, 9 packs",
    )
    .unwrap();
    data.imports.pending[0].store = Some(1);
    let draft = &data.imports.pending[0];
    assert_eq!(draft.review(&data).issues, [Some(Issue::Duplicate); 2]);
    data.imports.pending[0].rows[1].choice = Choice::Skip;
    assert!(data.apply_import(0, true).is_err());
    data.imports.pending[0].checked = true;
    for bad in ["0", "", "2.5", "10000", "-1"] {
        data.imports.pending[0].rows[0].quantity = bad.into();
        assert!(data.apply_import(0, true).is_err());
    }
    data.imports.pending[0].rows[0].quantity = "4".into();
    data.imports.pending[0].rows[0].special = true;
    assert!(data.apply_import(0, false).is_err());
    assert_eq!(data.orders, original);
    data.apply_import(0, true).unwrap();
    assert!(data.imports.pending.is_empty());
    assert_eq!(data.totals(1), (9, 4));
    assert_eq!(data.order(1, 2), Order::default());
}

#[test]
fn only_opted_in_matches_survive_for_the_same_store_name_code_and_size() {
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    let mut data = workspace();
    let text = "3 x Big rolls (A1, box)";
    queue(&mut data, text).unwrap();
    let draft = &mut data.imports.pending[0];
    draft.store = Some(1);
    draft.rows[0].choice = Choice::Product(2);
    draft.rows[0].quantity = "6".into();
    db.save(&data).unwrap();
    assert_eq!(db.load().unwrap().unwrap(), data);
    data.apply_import(0, false).unwrap();
    queue(&mut data, text).unwrap();
    data.imports.pending[0].store = Some(1);
    assert_eq!(data.imports.pending[0].review(&data).todo(), 1);
    data.imports.pending[0].remember = true;
    data.imports.pending[0].rows[0].choice = Choice::Product(2);
    data.apply_import(0, true).unwrap();
    db.save(&data).unwrap();
    let mut data = db.load().unwrap().unwrap();
    queue(&mut data, "3 x Big rolls (A1, box)\n2 x Big rolls (A1, bag)\n1 x Other (A1, box)\n4 x Big rolls (B1, box)").unwrap();
    data.imports.pending[0].store = Some(1);
    assert_eq!(
        data.imports.pending[0].review(&data).matches,
        [
            Match::Saved(2),
            Match::Missing,
            Match::Missing,
            Match::Missing
        ]
    );
    data.imports.pending[0].store = Some(2);
    assert_eq!(data.imports.pending[0].review(&data).todo(), 4);
    data.imports.clear_product(2);
    data.imports.pending[0].store = Some(1);
    assert_eq!(data.imports.pending[0].review(&data).todo(), 4);
}

#[test]
fn ambiguous_normalized_names_are_never_prefilled() {
    let mut data = workspace();
    data.products[1].name = "Small  rolls".into();
    queue(&mut data, "3 x small rolls").unwrap();
    assert_eq!(
        data.imports.pending[0].review(&data).matches,
        [Match::Missing]
    );
}
