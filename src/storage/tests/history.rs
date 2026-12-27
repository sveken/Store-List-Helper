use super::*;
use std::fs;

// A v2 queue as written before scanned images and source references were added.
pub(super) const PENDING: &str = r#"{
    "pending": [{
        "filename": "South.txt", "store": 2, "checked": false, "remember": true,
        "warnings": ["Check total"],
        "rows": [{
            "source": {"name": "Bins", "code": "A1", "size": "box", "quantity": 3, "special": false},
            "quantity": "6", "special": true, "choice": {"Product": 24}
        }]
    }],
    "aliases": [{"store": 2, "name": "reusable crates", "code": "", "size": "", "product": 24}]
}"#;

pub(super) fn pending() -> Workspace {
    Workspace {
        sample: false,
        imports: serde_json::from_str(PENDING).unwrap(),
        ..sample()
    }
}

pub(super) fn temp_folder(case: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = std::env::temp_dir().join(format!("list-{case}-{}-{nonce}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    folder
}

#[test]
fn v3_upgrade_and_layout_changes_leave_orders_and_history_intact() {
    use crate::report::ProductColumns;
    let dir = temp_folder("print-layouts");
    let path = dir.join("workspace.db");
    let mut original = Connection::open(&path).unwrap();
    for sql in [SCHEMA, ADD_IMPORTS, ADD_HISTORY] {
        original.execute_batch(sql).unwrap();
    }
    let tx = original.transaction().unwrap();
    legacy_sample_rows(&tx);
    tx.execute(
        "UPDATE workspace SET revision=7, delivery=?1, imports=?2",
        params![sample().delivery, PENDING],
    )
    .unwrap();
    archive::insert(&tx, &sample(), "New day").unwrap();
    tx.commit().unwrap();
    drop(original);
    assert_eq!(Storage::read_backup(&path).unwrap(), pending());
    let choice = Layout {
        fit: false,
        columns: ProductColumns::Two,
        hide_page_totals: true,
    };
    {
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.load().unwrap(), Some(pending()));
        assert_eq!(db.load_layouts().unwrap(), Layouts::default());
        db.save_layout(1, choice).unwrap();
        db.save_layout(
            3,
            Layout {
                columns: ProductColumns::One,
                ..Layout::default()
            },
        )
        .unwrap();
        assert_eq!(db.load().unwrap(), Some(pending()));
        assert_eq!(db.revision.get(), 7);
    }
    {
        let db = Storage::open(&path).unwrap();
        let settings = db.load_layouts().unwrap();
        assert_eq!(settings.get(1), choice);
        assert_eq!(settings.get(3).columns, ProductColumns::One);
        assert_eq!(settings.get(2), Layout::default());
        assert_eq!(db.load().unwrap(), Some(pending()));
        let history = db.history().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(db.archived_order(history[0].id).unwrap(), sample());
        db.db.execute_batch("PRAGMA query_only = ON").unwrap();
        assert!(db.save_layout(1, Layout::default()).is_err());
        assert_eq!(db.load_layouts().unwrap(), settings);
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn v2_upgrade_rolls_back_on_bad_imports_and_preserves_a_valid_review() {
    let dir = temp_folder("upgrade");
    let path = dir.join("workspace.db");
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db.execute_batch(ADD_IMPORTS).unwrap();
        let tx = db.transaction().unwrap();
        legacy_sample_rows(&tx);
        tx.execute(
            "UPDATE workspace SET revision=7, delivery=?1, imports='broken'",
            [sample().delivery],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    assert!(Storage::open(&path).is_err());
    {
        let db = Connection::open(&path).unwrap();
        assert_eq!(database_version(&db).unwrap(), 2);
        assert!(db.prepare("SELECT * FROM history").is_err());
        db.execute("UPDATE workspace SET imports=?1", [PENDING])
            .unwrap();
    }
    assert_eq!(Storage::read_backup(&path).unwrap(), pending());
    {
        let mut db = Storage::open(&path).unwrap();
        assert_eq!(db.load().unwrap(), Some(pending()));
        db.save_archived(&Workspace::default(), "Replaced catalogue")
            .unwrap();
        assert_eq!(
            db.archived_order(db.history().unwrap()[0].id).unwrap(),
            pending()
        );
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn only_explicit_replacements_archive_and_a_restore_is_itself_reversible() {
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    db.save(&sample()).unwrap();
    db.save(&pending()).unwrap();
    assert!(db.history().unwrap().is_empty());
    db.save_archived(&Workspace::default(), "New order")
        .unwrap();
    let runs = db.history().unwrap();
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.delivery, pending().delivery);
    assert_eq!(run.reason, "New order");
    assert_eq!((run.packs, run.pending), (17, 1));
    assert!(!run.saved_at.is_empty());
    let old = db.archived_order(run.id).unwrap();
    assert_eq!(old, pending());
    db.save_archived(&old, "Restored from history").unwrap();
    assert_eq!(db.load().unwrap(), Some(pending()));
    let runs = db.history().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(db.archived_order(runs[0].id).unwrap(), Workspace::default());
    assert_eq!(db.archived_order(run.id).unwrap(), pending());
}

#[test]
fn failed_restore_keeps_current_order_and_history_and_can_be_retried() {
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    db.save(&pending()).unwrap();
    db.save_archived(&sample(), "Replaced store order").unwrap();
    let old = db.archived_order(db.history().unwrap()[0].id).unwrap();
    db.db
        .execute_batch(
            "CREATE TRIGGER fail_restore BEFORE INSERT ON orders
             BEGIN SELECT RAISE(ABORT, 'simulated write failure'); END;",
        )
        .unwrap();
    assert!(db.save_archived(&old, "Restore").is_err());
    assert_eq!(db.history().unwrap().len(), 1);
    assert_eq!(db.revision.get(), 2);
    assert_eq!(db.load().unwrap(), Some(sample()));
    db.db.execute_batch("DROP TRIGGER fail_restore").unwrap();
    db.save_archived(&old, "Restore").unwrap();
    assert_eq!(db.load().unwrap(), Some(pending()));
    let runs = db.history().unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(db.archived_order(runs[0].id).unwrap(), sample());
}

#[test]
fn malformed_snapshots_cannot_drop_orders_or_bypass_pending_review_validation() {
    let mut db = Storage::open(Path::new(":memory:")).unwrap();
    db.save(&pending()).unwrap();
    db.save_archived(&sample(), "New order").unwrap();
    let mut duplicate = serde_json::to_value(pending()).unwrap();
    let rows = duplicate["orders"].as_array_mut().unwrap();
    rows.push(rows[0].clone());
    let mut orphan = pending();
    orphan.imports.pending[0].store = Some(9999);
    for invalid in [
        "{".into(),
        duplicate.to_string(),
        serde_json::to_string(&orphan).unwrap(),
    ] {
        db.db
            .execute("UPDATE history SET snapshot=?1", [invalid])
            .unwrap();
        let runs = db.history().unwrap();
        assert!(db.archived_order(runs[0].id).is_err());
        assert_eq!(db.load().unwrap(), Some(sample()));
    }
}

#[test]
fn backup_is_independent_preserves_history_and_never_overwrites_a_copy() {
    let dir = temp_folder("backup");
    let path = dir.join("workspace.db");
    let copies = dir.join("backups");
    let first;
    let second;
    {
        let mut db = Storage::open(&path).unwrap();
        assert!(db.backups().unwrap().is_empty());
        db.save(&sample()).unwrap();
        let stale = Storage::open(&path).unwrap();
        stale.load().unwrap();
        db.save_archived(&pending(), "Replaced store order")
            .unwrap();
        assert!(stale.create_backup().is_err());
        assert!(db.backups().unwrap().is_empty());
        first = db.create_backup().unwrap();
        let original = fs::read(&first).unwrap();
        db.save(&Workspace::default()).unwrap();
        second = db.create_backup().unwrap();
        assert_ne!(first, second);
        assert_eq!(db.backups().unwrap().len(), 2);
        assert_eq!(Storage::read_backup(&second).unwrap(), Workspace::default());
        let restored = Storage::read_backup(&first).unwrap();
        assert_eq!(restored, pending());
        db.save_archived(&restored, "Restored backup").unwrap();
        assert_eq!(db.load().unwrap(), Some(pending()));
        let runs = db.history().unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(db.archived_order(runs[0].id).unwrap(), Workspace::default());
        assert_eq!(db.archived_order(runs[1].id).unwrap(), sample());
        assert_eq!(fs::read(&first).unwrap(), original);
    }
    {
        let backup = Storage::open(&first).unwrap();
        let runs = backup.history().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(backup.archived_order(runs[0].id).unwrap(), sample());
    }
    for file in [first, second, path] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(copies).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn unsupported_modified_and_corrupt_backups_are_rejected_without_writing() {
    let dir = temp_folder("corrupt");
    let path = dir.join("workspace.db");
    let mut db = Storage::open(&path).unwrap();
    db.save(&sample()).unwrap();
    let copy = db.create_backup().unwrap();
    for sql in [
        "UPDATE products SET lists='[9999]' WHERE id=24",
        "UPDATE products SET lists='[2]' WHERE id=24; UPDATE stores SET name='' WHERE id=2",
        "UPDATE stores SET name='South' WHERE id=2;
         CREATE VIEW unexpected AS SELECT * FROM orders",
        "DROP VIEW unexpected; PRAGMA user_version=1000",
    ] {
        Connection::open(&copy).unwrap().execute_batch(sql).unwrap();
        let before = fs::read(&copy).unwrap();
        assert!(Storage::read_backup(&copy).is_err());
        assert_eq!(fs::read(&copy).unwrap(), before);
    }
    fs::write(&copy, b"not a database").unwrap();
    assert!(Storage::read_backup(&copy).is_err());
    assert_eq!(db.load().unwrap(), Some(sample()));
    assert!(db.history().unwrap().is_empty());
    drop(db);
    fs::remove_file(copy).unwrap();
    fs::remove_dir(dir.join("backups")).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
