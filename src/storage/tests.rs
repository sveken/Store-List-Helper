use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

mod history;
mod lists;

fn sample() -> Workspace {
    Workspace {
        delivery: "Monday – 8 am".into(),
        sample: true,
        lists: legacy_lists(),
        imports: Default::default(),
        stores: vec![
            Store {
                id: 16,
                name: "North".into(),
            },
            Store {
                id: 2,
                name: "South".into(),
            },
        ],
        products: vec![
            Product {
                id: 24,
                name: "Crates".into(),
                lists: vec![2],
            },
            Product {
                id: 8,
                name: "Café".into(),
                lists: vec![1],
            },
        ],
        orders: [
            (
                (2, 24),
                Order {
                    quantity: 3,
                    special: true,
                },
            ),
            (
                (16, 8),
                Order {
                    quantity: 14,
                    special: false,
                },
            ),
        ]
        .into(),
    }
}

// The original catalogue and order format, shared by the v1–v4 fixtures.
fn legacy_sample_rows(tx: &Transaction<'_>) {
    tx.execute_batch(
        "INSERT INTO stores VALUES (16, 0, 'North'), (2, 1, 'South');
         INSERT INTO products VALUES (24, 0, 'Crates', 1), (8, 1, 'Café', 0);
         INSERT INTO orders VALUES (2, 24, 3, 1), (16, 8, 14, 0);",
    )
    .unwrap();
}

#[test]
fn upgrading_the_manual_editor_keeps_saved_catalogue_and_quantities() {
    let path = std::env::temp_dir().join(format!("store-list-v1-{}.db", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let tx = db.transaction().unwrap();
        let data = sample();
        legacy_sample_rows(&tx);
        tx.execute(
            "UPDATE workspace SET revision=3, delivery=?1, sample=?2",
            params![data.delivery, data.sample],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(Storage::read_backup(&path).unwrap(), sample());
    assert_eq!(
        database_version(&Connection::open(&path).unwrap()).unwrap(),
        1
    );
    {
        let mut db = Storage::open(&path).unwrap();
        assert_eq!(db.load().unwrap(), Some(sample()));
        db.save(&sample()).unwrap();
    }
    let reopened = Storage::open(&path).unwrap();
    assert_eq!(reopened.load().unwrap(), Some(sample()));
    drop(reopened);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_saved_empty_list_is_distinct_from_first_launch() {
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    assert_eq!(storage.load().unwrap(), None);
    storage.save(&sample()).unwrap();
    storage.save(&Workspace::default()).unwrap();
    assert_eq!(storage.load().unwrap(), Some(Workspace::default()));
}

#[test]
fn reopening_preserves_order_and_ids_and_a_stale_window_cannot_overwrite() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("store-list-{}-{nonce}.sqlite", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    {
        let mut first = Storage::open(&path).unwrap();
        first.save(&sample()).unwrap();
    }
    {
        let mut first = Storage::open(&path).unwrap();
        let mut second = Storage::open(&path).unwrap();
        let mut current = first.load().unwrap().unwrap();
        assert_eq!(current, sample());
        let stale = second.load().unwrap().unwrap();
        current.sample = false;
        current.stores.reverse();
        current.products.remove(0);
        current.set_order(2, 24, Order::default());
        first.save(&current).unwrap();

        assert!(second.save(&stale).is_err());
        assert!(
            second
                .save_archived(&stale, "Restored from history")
                .is_err()
        );
        assert!(first.history().unwrap().is_empty());
        assert_eq!(second.load().unwrap(), Some(current.clone()));
        current.delivery.clear();
        second.save(&current).unwrap();
        assert_eq!(first.load().unwrap(), Some(current));
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failure_during_order_insertion_rolls_back_every_table_and_allows_retry() {
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&sample()).unwrap();
    storage
        .db
        .execute_batch(
            "CREATE TRIGGER fail_insert BEFORE INSERT ON orders
             BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
        )
        .unwrap();

    let mut edited = sample();
    edited.delivery.clear();
    edited.lists[1].name = "Chilled".into();
    edited.products[0].lists.push(1);
    edited.stores.reverse();
    edited.products[0].name = "Bags".into();
    assert!(
        storage
            .save(&edited)
            .unwrap_err()
            .contains("simulated write failure")
    );
    assert_eq!(storage.revision.get(), 1);
    assert_eq!(storage.load().unwrap(), Some(sample()));

    storage
        .db
        .execute_batch("DROP TRIGGER fail_insert")
        .unwrap();
    storage.save(&edited).unwrap();
    assert_eq!(storage.load().unwrap(), Some(edited));
}

#[test]
fn invalid_catalogues_are_rejected_on_save_and_load() {
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&sample()).unwrap();
    let mut invalid = sample();
    invalid.products[0].name = "CAFÉ".into();
    assert!(storage.save(&invalid).is_err());
    assert_eq!(storage.load().unwrap(), Some(sample()));

    storage
        .db
        .execute("UPDATE stores SET name = ''", [])
        .unwrap();
    assert!(storage.load().is_err());
}
