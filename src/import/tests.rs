use super::*;
mod manual;
mod matches;
use crate::model::{Order, Product, Store};
use crate::storage::Storage;

fn workspace() -> Workspace {
    Workspace {
        stores: vec![
            Store {
                id: 1,
                name: "East".into(),
            },
            Store {
                id: 2,
                name: "West".into(),
            },
        ],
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
