use super::*;

fn catalogue() -> Workspace {
    Workspace {
        stores: vec![Store::new(1, "East"), Store::new(2, "West")],
        products: vec![
            Product {
                id: 1,
                name: "Café".into(),
                lists: vec![1],
            },
            Product {
                id: 2,
                name: "Boxes".into(),
                lists: vec![2],
            },
        ],
        ..Workspace::default()
    }
}

#[test]
fn changing_a_flag_moves_the_whole_quantity_and_zero_clears_the_cell() {
    let mut workspace = catalogue();
    let mut order = Order {
        quantity: 5,
        special: false,
    };
    workspace.set_order(1, 1, order);
    workspace.set_order(
        2,
        1,
        Order {
            quantity: 2,
            special: false,
        },
    );
    workspace.set_order(1, 2, order);
    assert_eq!(workspace.totals(1), (7, 0));

    order.special = true;
    workspace.set_order(1, 1, order);
    assert_eq!(workspace.totals(1), (2, 5));
    assert_eq!(workspace.totals(2), (5, 0));

    order.quantity = 0;
    workspace.set_order(1, 1, order);
    assert_eq!(workspace.order(1, 1), Order::default());
    assert_eq!(workspace.totals(1), (2, 0));
    workspace.validate().unwrap();
}

#[test]
fn specials_share_only_the_flag_for_the_same_product_in_the_same_group() {
    let mut data = catalogue();
    data.stores.push(Store::new(3, "North"));
    data.stores.push(Store::new(4, "South"));
    data.stores.push(Store::new(5, "South West"));
    for (store, group) in data
        .stores
        .iter_mut()
        .zip(["City", "City", "Coast", "Coast"])
    {
        store.specials_group = Some(group.into());
    }
    let order = |quantity, special| Order { quantity, special };
    for store in 1..=5 {
        data.set_order(store, 1, order(store as u32, false));
    }
    data.set_order(1, 2, order(8, true));
    assert_eq!(data.order(2, 2), Order::default());
    assert!(data.shared_specials(2).contains(&2));
    assert!(data.shared_specials(5).is_empty());

    data.set_order(1, 1, order(1, true));
    assert_eq!(data.totals(1), (12, 3));
    assert_eq!(data.order(2, 1), order(2, true));
    data.set_order(3, 1, order(3, true));
    assert_eq!(data.totals(1), (5, 10));
    data.set_order(2, 1, order(7, false));
    assert_eq!(data.totals(1), (13, 7));
    assert!(!data.order(1, 1).special);
    assert_eq!(data.totals(2), (0, 8));
    data.set_order(4, 1, Order::default());
    assert_eq!(data.totals(1), (13, 3));
    assert!(data.order(3, 1).special);
    data.validate().unwrap();
}

#[test]
fn specials_group_names_must_be_clear_and_consistent() {
    let mut data = catalogue();
    data.stores[0].specials_group = Some("City".into());
    for name in [
        "",
        " City",
        "City ",
        "City\nWest",
        "CITY",
        "This store only",
        &"x".repeat(25),
    ] {
        data.stores[1].specials_group = Some(name.into());
        assert!(data.validate().is_err());
    }
    data.stores[1].specials_group = Some("City".into());
    data.validate().unwrap();
}

#[test]
fn ids_and_names_must_be_unique_within_each_catalogue() {
    let mut workspace = catalogue();
    workspace.validate().unwrap();
    for id in [-1, 0, 1] {
        workspace.stores[1].id = id;
        assert!(workspace.validate().is_err());
    }
    workspace.stores[1].id = 2;
    for name in ["", "  ", " Boxes", "Boxes ", "CAFÉ", "Bo\txes", "Bo\0xes"] {
        workspace.products[1].name = name.into();
        assert!(workspace.validate().is_err());
    }
    workspace.products[1].name = "East".into();
    workspace.validate().unwrap();
}

#[test]
fn text_limits_count_characters() {
    let mut workspace = catalogue();
    workspace.stores[0].name = "é".repeat(24);
    workspace.products[0].name = "é".repeat(64);
    workspace.delivery = "é".repeat(48);
    workspace.validate().unwrap();
    workspace.stores[0].name.push('a');
    assert!(workspace.validate().is_err());
    workspace.stores[0].name.pop();
    workspace.products[0].name.push('a');
    assert!(workspace.validate().is_err());
    workspace.products[0].name.pop();
    workspace.delivery.push('a');
    assert!(workspace.validate().is_err());
    workspace.delivery = "Monday\nMorning".into();
    assert!(workspace.validate().is_err());
}

#[test]
fn order_quantities_and_references_are_checked_even_for_loaded_orders() {
    let mut workspace = catalogue();
    for quantity in [0, 10000] {
        workspace.orders.insert(
            (1, 1),
            Order {
                quantity,
                special: true,
            },
        );
        assert!(workspace.validate().is_err());
    }
    workspace.set_order(
        1,
        1,
        Order {
            quantity: 9999,
            special: true,
        },
    );
    workspace.validate().unwrap();
    workspace.stores.remove(0);
    assert!(workspace.validate().is_err());
    workspace.stores = catalogue().stores;
    workspace.products.remove(0);
    assert!(workspace.validate().is_err());
}

#[test]
fn old_packing_lists_use_sp_and_invalid_markers_cannot_be_saved() {
    let old: List =
        serde_json::from_str(r#"{"id":1,"name":"Inside","kind":{"Packing":{"shortage":false}}}"#)
            .unwrap();
    assert_eq!(old, List::packing(1, "Inside", false));
    let mut data = catalogue();
    for marker in ["", " ", "S P", "ABCDE", "3", "&P", "S\"", "S\n"] {
        data.lists[1].kind = ListKind::Packing {
            shortage: false,
            special_marker: marker.into(),
            marker_style: MarkerStyle::default(),
        };
        let error = data.validate().unwrap_err();
        assert!(error.contains("special marker") && error.contains("Inside"));
    }
}

#[test]
fn saved_marker_styles_keep_their_font_without_enabling_highlights() {
    let kind: ListKind = serde_json::from_str(
        r#"{"Packing":{"shortage":true,"special_marker":"SALE","marker_style":{"bold":true,"italic":false}}}"#,
    ).unwrap();
    assert_eq!(
        kind,
        ListKind::Packing {
            shortage: true,
            special_marker: "SALE".into(),
            marker_style: MarkerStyle {
                bold: true,
                italic: false,
                highlight: false
            },
        }
    );
}

#[test]
fn lists_allow_overlap_but_reject_ambiguous_or_dangling_references() {
    let mut data = catalogue();
    data.products[0].lists.push(2);
    data.lists.push(List::totals(9, "Everything", vec![1, 2]));
    data.validate().unwrap();
    for invalid in [vec![], vec![1, 1], vec![1, 13], vec![3], vec![9]] {
        let mut bad = data.clone();
        bad.products[0].lists.clone_from(&invalid);
        assert!(bad.validate().is_err());
        let mut bad = data.clone();
        bad.lists[3] = List::totals(9, "Everything", invalid);
        assert!(bad.validate().is_err());
    }
    for columns in [vec![], vec![TotalColumn::Total, TotalColumn::Total]] {
        let mut bad = data.clone();
        bad.lists[3].kind = ListKind::Totals {
            sources: vec![1],
            columns,
        };
        assert!(bad.validate().is_err());
    }
    for name in ["", "inside", " invalid", "a\nb", &"a".repeat(41)] {
        let mut bad = data.clone();
        bad.lists[3].name = name.into();
        assert!(bad.validate().is_err());
    }
    data.lists[3].id = 1;
    assert!(data.validate().is_err());
}

#[test]
fn removing_a_list_never_loses_products_orders_or_the_last_source_of_a_total() {
    let mut data = catalogue();
    data.set_order(
        1,
        1,
        Order {
            quantity: 17,
            special: true,
        },
    );
    let original = data.clone();
    assert!(data.remove_list(1).is_err());
    assert_eq!(data, original);
    data.products[0].lists.push(2);
    assert!(data.remove_list(1).is_err()); // The only source of Master.
    data.lists[0] = List::totals(3, "Both", vec![1, 2]);
    data.remove_list(1).unwrap();
    assert_eq!(data.lists[0], List::totals(3, "Both", vec![2]));
    assert_eq!(data.orders, original.orders);
    assert_eq!(data.products.len(), 2);
    assert!(data.products.iter().all(|p| p.lists == [2]));
    data.remove_list(3).unwrap();
    assert!(data.remove_list(2).is_err());
    data.validate().unwrap();
    assert!(
        Workspace {
            lists: vec![],
            ..Workspace::default()
        }
        .validate()
        .is_err()
    );
}
