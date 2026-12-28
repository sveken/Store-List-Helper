use super::*;
use crate::{model::List, sample};

#[test]
fn saving_combines_only_group_members_specials_and_leaving_keeps_current_flags() {
    let mut data = sample::workspace();
    let original = data.clone();
    let mut catalogue = Catalogue::new(&data);
    for store in &mut catalogue.draft.stores[..2] {
        store.specials_group = Some("Local".into());
    }
    assert!(catalogue.draft.specials_to_share().contains(&(2, 3)));
    assert!(catalogue.draft.validate().is_err());
    assert_eq!(catalogue.draft.orders, original.orders);
    catalogue.draft.stores[0].name.clear();
    assert!(catalogue.apply(&mut data).is_err());
    assert_eq!(data, original);
    catalogue.draft.stores[0]
        .name
        .clone_from(&original.stores[0].name);
    assert!(catalogue.apply(&mut data).unwrap());
    data.validate().unwrap();
    assert_eq!(data.orders.len(), original.orders.len());
    for (&(store, product), order) in &data.orders {
        let mut expected = original.order(store, product);
        if store <= 2 {
            expected.special |= original.order(3 - store, product).special;
        }
        assert_eq!(*order, expected);
    }
    let combined = data.orders.clone();
    let mut catalogue = Catalogue::new(&data);
    catalogue.draft.stores[1].specials_group = None;
    assert!(catalogue.apply(&mut data).unwrap());
    assert_eq!(data.orders, combined);
    let mut order = data.order(1, 3);
    order.special = false;
    data.set_order(1, 3, order);
    assert!(data.order(2, 3).special);
}

#[test]
fn list_edits_keep_reviewed_scans_and_invalid_drafts_do_not_touch_the_order() {
    let mut data = sample::workspace();
    data.imports
        .queue("Scan".into(), crate::import::scan::tests::scanned_order())
        .unwrap();
    data.imports.pending[0].checked = true;
    let original = data.clone();
    let mut editor = Catalogue::lists(&data);
    editor.draft.lists.push(List::packing(70, "Inside", true));
    editor.draft.products[0].lists.push(70);
    assert!(editor.apply(&mut data).is_err());
    assert_eq!(data, original);
    editor.draft.lists.last_mut().unwrap().name = "Express".into();
    editor.draft.lists.reverse();
    assert!(editor.apply(&mut data).unwrap());
    assert_eq!(data.products[0].lists, [1, 70]);
    assert_eq!(data.imports, original.imports);
    assert_eq!(data.orders, original.orders);
    let mut editor = Catalogue::new(&data);
    editor.draft.products[0].name = "New product name".into();
    assert!(editor.apply(&mut data).unwrap());
    assert!(!data.imports.pending[0].checked);
}

#[test]
fn list_manager_fits_a_small_window_with_many_lists_and_products() {
    let ctx = Context::default();
    configure(&ctx);
    let mut data = sample::workspace();
    for id in 10..60 {
        data.lists
            .push(List::packing(id, format!("{} {id}", "W".repeat(35)), false));
    }
    for id in 30..200 {
        data.products.push(Product {
            id,
            name: format!("{} {id}", "W".repeat(60)),
            lists: vec![1],
        });
    }
    let mut catalogue = Catalogue::lists(&data);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920., 570.));
    for index in [0, 1, 2] {
        catalogue.manager.select(index);
        for _ in 0..6 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let (_, changed) = catalogue.show(ctx, &mut data);
                    assert!(!changed);
                },
            );
        }
        let modal = ctx.memory(|mem| mem.area_rect("catalogue")).unwrap();
        assert!(
            screen.contains_rect(modal),
            "List {index} exceeds the window: {modal:?}"
        );
    }
    assert_eq!(data, catalogue.draft);
}
