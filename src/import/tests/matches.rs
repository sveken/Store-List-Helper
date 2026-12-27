use super::*;

fn choose(data: &mut Workspace, store: i64, product: i64, scope: Scope) {
    let draft = &mut data.imports.pending[0];
    draft.set_store(Some(store));
    draft.rows[0].choice = Choice::Product(product);
    draft.rows[0].scope = Some(scope);
}

#[test]
fn similar_names_require_confirmation_and_follow_catalogue_changes() {
    let mut data = workspace();
    queue(&mut data, "2 x Small roll\n1 x Unlisted").unwrap();
    data.imports.pending[0].set_store(Some(1));
    let mut cache = SuggestionCache::default();
    let mut review = |data: &Workspace| data.imports.pending[0].review_with(data, Some(&mut cache));
    let result = review(&data);
    assert_eq!(result.suggestions, [Some(1), None]);
    assert_eq!(result.issues, [Some(Issue::Product); 2]);
    assert!(data.apply_import(0, false).is_err());

    // A later row already using this product must suppress the shortcut.
    data.imports.pending[0].rows[1].choice = Choice::Product(1);
    assert_eq!(review(&data).suggestions, [None, None]);
    data.imports.pending[0].rows[1].choice = Choice::Skip;
    assert_eq!(review(&data).suggestions, [Some(1), None]);
    data.products[1].name = "Small rollz".into();
    assert_eq!(review(&data).suggestions, [None, None]);
    data.products[1].name = "Small  rolls".into();
    assert_eq!(review(&data).suggestions, [None, None]);
    data.products[1].name = "Small roll".into();
    let result = review(&data);
    assert_eq!(result.matches, [Match::Exact(2), Match::Skipped]);
    assert_eq!(result.suggestions, [None, None]);
}

#[test]
fn two_plausible_readings_for_different_products_require_a_choice() {
    let mut data = workspace();
    data.products[0].name = "Oat loaf".into();
    let mut order = scan::tests::scanned_order();
    order.lines[0].name = "Oatloaf".into();
    order.lines[0].retry_name = "Large rolls".into();
    data.imports.queue("fixture.pdf".into(), order).unwrap();
    let draft = &data.imports.pending[0];
    let review = draft.review_with(&data, Some(&mut SuggestionCache::default()));
    assert_eq!(review.matches[0], Match::Missing);
    assert_eq!(review.suggestions[0], None);
}

#[test]
fn different_or_missing_pack_counts_need_a_manual_choice() {
    let mut data = workspace();
    let mut order = scan::tests::scanned_order();
    order.lines[0].quantity = 3;
    data.imports.queue("fixture.pdf".into(), order).unwrap();
    let mut cache = SuggestionCache::default();
    for (product, first, retry, expected) in [
        (
            "Plain rolls 4PK",
            "Plain rolls 4P1<",
            "Plain rolls 4PK",
            Some(1),
        ),
        (
            "Plain rolls 4PK",
            "Plain rolls 6PK",
            "Plain rolls 4PK",
            None,
        ),
        ("Plain rolls 4PK", "Plain rolls 6PK", "", None),
        ("Plain rolls 4PK", "Plain rolls PK", "", None),
        ("Plain rolls", "Plain rolls 4PK", "Plain rolls", None),
        (
            "Plain rolls 4PK",
            "Plain rolls 4x250g.",
            "Plain rolls 4PK",
            None,
        ),
        (
            "Plain rolls 4PK",
            "Plain rolls 4PK 250G",
            "Plain rolls 4PK",
            None,
        ),
        ("Plain rolls 4PK", "Plain roll 4PK", "Plain rolls 6PK", None),
    ] {
        data.products[0].name = product.into();
        let row = &mut data.imports.pending[0].rows[0];
        row.source.name = first.into();
        row.source.retry_name = retry.into();
        let review = data.imports.pending[0].review_with(&data, Some(&mut cache));
        assert_eq!(review.matches[0], Match::Missing);
        assert_eq!(
            review.suggestions[0], expected,
            "{product} / {first} / {retry}"
        );
    }
}

#[test]
fn a_second_reading_survives_reopening_without_changing_the_source_or_saved_rules() {
    let mut data = workspace();
    let mut order = scan::tests::scanned_order();
    order.lines[0].name = "Small".into();
    order.lines[0].retry_name = "Small rolls".into();
    order.lines[0].quantity = 2;
    data.imports
        .queue("fixture.pdf".into(), order.clone())
        .unwrap();
    order.lines[0].retry_name.clear();
    assert!(
        data.imports
            .queue("fixture.pdf".into(), order.clone())
            .is_err()
    );
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    let mut data = storage.load().unwrap().unwrap();
    let draft = &data.imports.pending[0];
    let mut cache = SuggestionCache::default();
    let review = draft.review_with(&data, Some(&mut cache));
    assert_eq!(draft.rows[0].source.name, "Small");
    assert_eq!(review.matches[0], Match::Missing);
    assert_eq!(review.suggestions[0], Some(1));
    assert_eq!(draft.rows[0].ranked_products(&data.products)[0], 1);

    // An explicit choice wins. Reusing the rule depends on the original name.
    choose(&mut data, 1, 2, Scope::All);
    data.imports.pending[0].rows[0].special_verified = true;
    data.imports.pending[0].checked = true;
    data.apply_import(0, false).unwrap();
    assert_eq!(data.order(1, 2).quantity, 2);
    order.lines[0].retry_name = "Small roll".into();
    data.imports.queue("next.pdf".into(), order).unwrap();
    let review = data.imports.pending[0].review_with(&data, Some(&mut cache));
    assert_eq!(review.matches[0], Match::Saved(2));
    assert_eq!(review.suggestions[0], None);
}

#[test]
fn local_suggestions_and_reused_codes_never_assign_a_product() {
    let mut data = workspace();
    data.imports =
        serde_json::from_str(r#"{"suggestions":[{"name":"former name","product":2}]}"#).unwrap();
    let order = "3 x Former name (A1, box)";
    queue(&mut data, order).unwrap();
    let draft = &data.imports.pending[0];
    assert_eq!(data.imports.suggestion(&draft.rows[0].source), Some(2));
    assert_eq!(draft.review(&data).matches, [Match::Missing]);
    choose(&mut data, 1, 2, Scope::All);
    assert!(data.imports.aliases.is_empty());
    data.apply_import(0, false).unwrap();
    queue(
        &mut data,
        "4 x New name (A1, box)\n1 x Former name (B2, box)\n2 x Former name (A1, bag)",
    )
    .unwrap();
    assert_eq!(
        data.imports.pending[0].review(&data).matches,
        [Match::Missing; 3]
    );
    data.imports.clear_product(2);
    assert!(data.imports.aliases.is_empty());
    assert!(
        data.imports
            .suggestion(&Line {
                name: "Former name".into(),
                ..Default::default()
            })
            .is_none()
    );
}

#[test]
fn store_overrides_global_and_use_once_preserves_both_after_reopen() {
    let mut data = workspace();
    let text = "3 x Alternative (A1, box)";
    for (store, product, scope) in [
        (1, 1, Scope::All),
        (2, 2, Scope::Store),
        (2, 1, Scope::Once),
    ] {
        queue(&mut data, text).unwrap();
        choose(&mut data, store, product, scope);
        data.apply_import(0, true).unwrap();
    }
    assert_eq!(data.order(2, 1).quantity, 3);
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    db.save(&data).unwrap();
    let mut data = db.load().unwrap().unwrap();
    queue(&mut data, "7 x ALTERNATIVE (a1, BOX)").unwrap();
    let result = |d: &Workspace| d.imports.pending[0].review(d).matches[0];
    assert_eq!(result(&data), Match::Saved(1));
    data.imports.pending[0].set_store(Some(2));
    assert_eq!(result(&data), Match::Saved(2));
    data.imports.pending[0].set_store(Some(1));
    assert_eq!(result(&data), Match::Saved(1));
    data.imports.clear_store(2);
    assert_eq!(data.imports.aliases.len(), 1);
    assert_eq!(result(&data), Match::Saved(1));
}

#[test]
fn changing_store_does_not_silently_teach_another_store() {
    let mut data = workspace();
    queue(&mut data, "3 x Small").unwrap();
    choose(&mut data, 1, 1, Scope::Store);
    data.imports.pending[0].set_store(Some(2));
    data.apply_import(0, false).unwrap();
    assert!(data.imports.aliases.is_empty());
    assert_eq!(data.order(2, 1).quantity, 3);
}

#[test]
fn conflicting_future_mappings_need_a_choice() {
    let mut data = workspace();
    queue(&mut data, "2 x Loaf\n3 x Loaf").unwrap();
    choose(&mut data, 1, 1, Scope::All);
    let row = &mut data.imports.pending[0].rows[1];
    row.choice = Choice::Product(2);
    row.scope = Some(Scope::All);
    assert_eq!(
        data.imports.pending[0].review(&data).issues,
        [Some(Issue::Mapping); 2]
    );
    assert!(data.apply_import(0, false).is_err());
    assert!(data.imports.aliases.is_empty());
    data.imports.pending[0].rows[1].scope = Some(Scope::Once);
    data.apply_import(0, false).unwrap();
    assert_eq!(data.imports.aliases.len(), 1);
}

#[test]
fn source_references_ignored_for_duplicate_detection_and_renamed_copies_warn() {
    let mut data = workspace();
    queue(&mut data, "2 x Small rolls").unwrap();
    data.imports.pending[0].rows[0].source.location.clear();
    assert!(queue(&mut data, "2 x Small rolls").is_err());
    let order = paste("2 x Small rolls").unwrap();
    data.imports.queue("renamed.txt".into(), order).unwrap();
    let copy = paste("2 x Small rolls").unwrap();
    assert!(data.imports.queue("renamed.txt".into(), copy).is_err());
    let draft = &mut data.imports.pending[1];
    draft.set_store(Some(2));
    assert!(!draft.warnings.is_empty());
    assert!(data.apply_import(1, false).is_err());
}
