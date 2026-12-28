use super::history::{PENDING, pending, temp_folder};
use super::*;
use crate::model::{List, ListKind, TotalColumn};
use crate::report::ProductColumns;
use std::fs;

// History was written with product groups and no list definitions before v5.
const OLD_SNAPSHOT: &str = r#"{
    "delivery": "Monday – 8 am", "sample": true,
    "stores": [{"id":16,"name":"North"},{"id":2,"name":"South"}],
    "products": [{"id":24,"name":"Crates","group":"Backroom"},{"id":8,"name":"Café","group":"Inside"}],
    "orders": [[[2,24],{"quantity":3,"special":true}],[[16,8],{"quantity":14,"special":false}]],
    "imports": {"pending":[],"aliases":[]}
}"#;

#[test]
fn v4_backup_and_upgrade_keep_orders_reviews_history_and_all_three_layouts() {
    let dir = temp_folder("v4");
    let path = dir.join("workspace.db");
    {
        let mut original = Connection::open(&path).unwrap();
        let tx = original.transaction().unwrap();
        for sql in [SCHEMA, ADD_IMPORTS, ADD_HISTORY, ADD_LAYOUTS] {
            tx.execute_batch(sql).unwrap();
        }
        legacy_sample_rows(&tx);
        tx.execute(
            "UPDATE workspace SET revision=9, delivery=?1, imports=?2",
            params![sample().delivery, PENDING],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO history (reason, delivery, packs, pending, snapshot)
             VALUES ('New day', ?1, 17, 0, ?2)",
            params![sample().delivery, OLD_SNAPSHOT],
        )
        .unwrap();
        tx.execute_batch(
            r#"INSERT INTO print_layouts VALUES
                ('Master',   '{"fit":false,"columns":"Auto"}'),
                ('Inside',   '{"fit":true,"columns":"Two"}'),
                ('Backroom', '{"fit":false,"columns":"One"}');"#,
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let before = fs::read(&path).unwrap();
    let restored = Storage::read_backup(&path).unwrap();
    assert_eq!(restored, pending());
    assert_eq!(fs::read(&path).unwrap(), before);
    {
        let mut db = Storage::open(&path).unwrap();
        assert_eq!(database_version(&db.db).unwrap(), MIGRATIONS.len());
        assert_eq!(db.load().unwrap(), Some(pending()));
        assert_eq!(db.revision.get(), 9);
        let history = db.history().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(db.archived_order(history[0].id).unwrap(), sample());
        let snapshot: String = db
            .db
            .query_row("SELECT snapshot FROM history", [], |row| row.get(0))
            .unwrap();
        assert_eq!(snapshot, OLD_SNAPSHOT);
        let layouts = db.load_layouts().unwrap();
        assert_eq!(
            layouts.get(1),
            Layout {
                fit: true,
                columns: ProductColumns::Two,
                hide_page_totals: false,
            }
        );
        assert_eq!(
            layouts.get(2),
            Layout {
                fit: false,
                columns: ProductColumns::One,
                hide_page_totals: false,
            }
        );
        assert_eq!(
            layouts.get(3),
            Layout {
                fit: false,
                columns: ProductColumns::Auto,
                hide_page_totals: false,
            }
        );
        db.save(&Workspace::default()).unwrap();
        db.save_archived(&restored, "Restored backup").unwrap();
        assert_eq!(db.load().unwrap(), Some(pending()));
        assert_eq!(db.load_layouts().unwrap(), layouts);
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn named_lists_round_trip_through_renames_history_and_backup_restore() {
    let dir = temp_folder("named-lists");
    let path = dir.join("workspace.db");
    let mut data = pending();
    data.lists.push(List::packing(42, "Cold room", true));
    data.lists.push(List {
        id: 19,
        name: "Dispatch".into(),
        kind: ListKind::Totals {
            sources: vec![2, 42],
            columns: vec![TotalColumn::Special, TotalColumn::Total],
        },
    });
    data.products[0].lists.push(42);
    data.products[1].lists.push(42);
    let choice = Layout {
        fit: false,
        columns: ProductColumns::Two,
        hide_page_totals: true,
    };
    {
        let mut db = Storage::open(&path).unwrap();
        db.save(&data).unwrap();
        db.save_layout(42, choice).unwrap();
        data.lists[3].name = "Chiller".into();
        data.lists.reverse();
        db.save(&data).unwrap();
    }
    let backup;
    {
        let mut db = Storage::open(&path).unwrap();
        assert_eq!(db.load().unwrap(), Some(data.clone()));
        let layouts = db.load_layouts().unwrap();
        assert_eq!(layouts.get(42), choice);
        assert_eq!(layouts.get(19), Layout::default());
        backup = db.create_backup().unwrap();
        db.save_archived(&Workspace::default(), "Replaced catalogue")
            .unwrap();
        assert_eq!(
            db.archived_order(db.history().unwrap()[0].id).unwrap(),
            data
        );
        let restored = Storage::read_backup(&backup).unwrap();
        assert_eq!(restored, data);
        db.save_archived(&restored, "Restored backup").unwrap();
        assert_eq!(db.load().unwrap(), Some(data));
        assert_eq!(db.load_layouts().unwrap(), layouts);
    }
    fs::remove_file(backup).unwrap();
    fs::remove_dir(dir.join("backups")).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
