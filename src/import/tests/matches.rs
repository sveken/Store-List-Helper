use super::*;

fn choose(data: &mut Workspace, store: i64, product: i64, scope: Scope) {
    let draft = &mut data.imports.pending[0];
    draft.set_store(Some(store));
    draft.rows[0].choice = Choice::Product(product);
    draft.rows[0].scope = Some(scope);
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
