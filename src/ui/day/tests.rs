use super::*;
use crate::import::{self, Choice, Match, Parsed, Scope};
use rust_xlsxwriter::Workbook;
use std::fs;

#[test]
fn clearing_the_demo_starts_a_generic_editable_catalogue() {
    let data = crate::sample::workspace();
    let mut storage = Storage::open(std::path::Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    let mut app = App::new(&Context::default(), data.clone(), storage);
    app.start_day("Monday", true).unwrap();
    assert!(app.data.stores.is_empty() && app.data.products.is_empty() && !app.data.sample);
    assert_eq!(app.data.packing_lists().count(), 1);
    assert_eq!(app.data.lists.iter().filter(|l| l.is_totals()).count(), 1);
    assert!(
        app.data
            .lists
            .iter()
            .all(|list| data.list(list.id).is_none())
    );
    assert!(app.data.list(app.preview.list()).is_some());
    app.data.validate().unwrap();
    assert_eq!(app.storage.load().unwrap().unwrap(), app.data);
    assert_eq!(
        app.storage
            .archived_order(app.storage.history().unwrap()[0].id)
            .unwrap(),
        data
    );
}

#[test]
fn new_day_after_restart_keeps_catalogue_and_matches_without_the_original_workbook() {
    let folder = std::env::temp_dir().join(format!("daily-list-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let workbook = folder.join("catalogue.xlsx");
    let database = folder.join("workspace.db");
    let mut book = Workbook::new();
    let store = book.add_worksheet().set_name("South").unwrap();
    store
        .write_row(0, 0, ["Product", "Quantity", "On Special"])
        .unwrap();
    store.write_string(1, 0, "Rye loaf").unwrap();
    let inside = book.add_worksheet().set_name("Inside List").unwrap();
    inside.write_string(0, 0, "Product").unwrap();
    inside.write_string(1, 0, "Rye loaf").unwrap();
    book.save(&workbook).unwrap();
    let Parsed::Template(mut first) = import::read(&workbook).unwrap() else {
        panic!("Expected a catalogue");
    };
    fs::remove_file(workbook).unwrap();

    first.delivery = "Tuesday".into();
    first.lists.push(List::packing(23, "Early shift", false));
    first.products[0].lists.push(23);
    first.lists.push(List::totals(24, "Dispatch", vec![1, 23]));
    let source = "4 x Dark rye (A1, loaf)";
    first
        .imports
        .queue("Pasted email".into(), import::paste(source).unwrap())
        .unwrap();
    let draft = &mut first.imports.pending[0];
    draft.set_store(Some(1));
    draft.rows[0].choice = Choice::Product(1);
    draft.rows[0].scope = Some(Scope::Store);
    draft.rows[0].special = true;
    first.apply_import(0, false).unwrap();
    first
        .imports
        .queue("Other.txt".into(), import::paste("6 x Rye loaf").unwrap())
        .unwrap();
    first.imports.pending[0].rows[0].quantity = "7".into();
    Storage::open(&database).unwrap().save(&first).unwrap();

    let storage = Storage::open(&database).unwrap();
    let data = storage.load().unwrap().unwrap();
    assert_eq!(data, first);
    let ctx = Context::default();
    let mut app = App::new(&ctx, data, storage);
    app.step = Step::Review;
    app.start_day("Wednesday", false).unwrap();
    assert!(app.step == Step::Import);
    assert!(app.data.orders.is_empty() && app.data.imports.pending.is_empty());
    assert_eq!(app.data.stores, first.stores);
    assert_eq!(app.data.products, first.products);
    assert_eq!(app.data.lists, first.lists);
    drop(app);

    let stored = Storage::open(&database).unwrap();
    let mut second = stored.load().unwrap().unwrap();
    assert_eq!(second.lists, first.lists);
    assert_eq!(second.delivery, "Wednesday");
    let runs = stored.history().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].packs, runs[0].pending), (4, 1));
    assert_eq!(stored.archived_order(runs[0].id).unwrap(), first);
    second
        .imports
        .queue("Pasted email".into(), import::paste(source).unwrap())
        .unwrap();
    second.imports.pending[0].set_store(Some(1));
    assert_eq!(
        second.imports.pending[0].review(&second).matches,
        [Match::Saved(1)]
    );
    assert!(!second.imports.pending[0].rows[0].special);

    // A stale window must keep its current work and cannot replace the latest day.
    let mut stale = App::new(&ctx, stored.load().unwrap().unwrap(), stored);
    stale.step = Step::Output;
    let mut other = Storage::open(&database).unwrap();
    other.load().unwrap();
    other.save(&second).unwrap();
    assert!(stale.start_day("Thursday", false).is_err());
    assert!(stale.step == Step::Output);
    assert_eq!(stale.data.delivery, "Wednesday");
    assert_eq!(other.history().unwrap().len(), 1);
    assert_eq!(other.load().unwrap().unwrap(), second);
    drop(other);
    drop(stale);
    fs::remove_file(database).unwrap();
    fs::remove_dir(folder).unwrap();
}

#[test]
fn starting_from_output_resets_only_the_order_and_avoids_empty_history_records() {
    use crate::report::{Layout, ProductColumns};
    let mut data = crate::sample::workspace();
    data.orders.retain(|&(store, _), _| store != 2);
    data.stores[0].specials_group = Some("North".into());
    data.stores[1].specials_group = Some("North".into());
    assert!(data.shared_specials(2).contains(&3));
    data.sample = false;
    let mut storage = Storage::open(std::path::Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    let layout = Layout {
        fit: false,
        columns: ProductColumns::Two,
        hide_page_totals: true,
    };
    storage.save_layout(1, layout).unwrap();
    let mut app = App::new(&Context::default(), data.clone(), storage);
    app.step = Step::Output;
    app.start_day("", false).unwrap();
    assert!(app.step == Step::Import);
    assert!(app.data.delivery.is_empty());
    assert_eq!(app.data.products, data.products);
    assert_eq!(app.data.stores, data.stores);
    assert!(app.data.orders.is_empty());
    assert!(app.data.shared_specials(2).is_empty());
    assert_eq!(app.preview.options().layouts.get(1), layout);
    assert!(
        app.output_ready(),
        "Blank lists can be printed with a custom layout"
    );
    app.start_day("Next run", false).unwrap();
    let runs = app.storage.history().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(app.storage.archived_order(runs[0].id).unwrap(), data);
}
