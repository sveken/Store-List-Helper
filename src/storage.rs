mod archive;
mod backup;
pub(crate) mod order_rows;

use std::cell::Cell;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::model::{Order, Product, Store, Workspace, legacy_lists};
use crate::report::{Layout, Layouts};
pub(crate) use archive::Run;

pub struct Storage {
    db: Connection,
    backup_dir: PathBuf,
    // Last revision this window successfully read or wrote.
    revision: Cell<i64>,
}

const STALE: &str = "The saved list changed elsewhere. Reopen it before making more edits.";

const SCHEMA: &str = "
    CREATE TABLE workspace (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        revision INTEGER NOT NULL CHECK (revision >= 0),
        delivery TEXT NOT NULL,
        sample INTEGER NOT NULL CHECK (sample IN (0, 1))
    ) STRICT;
    INSERT INTO workspace VALUES (1, 0, '', 0);
    CREATE TABLE stores (
        id INTEGER PRIMARY KEY,
        position INTEGER NOT NULL UNIQUE,
        name TEXT NOT NULL
    ) STRICT;
    CREATE TABLE products (
        id INTEGER PRIMARY KEY,
        position INTEGER NOT NULL UNIQUE,
        name TEXT NOT NULL,
        backroom INTEGER NOT NULL CHECK (backroom IN (0, 1))
    ) STRICT;
    CREATE TABLE orders (
        store_id INTEGER NOT NULL REFERENCES stores(id),
        product_id INTEGER NOT NULL REFERENCES products(id),
        quantity INTEGER NOT NULL CHECK (quantity BETWEEN 1 AND 9999),
        special INTEGER NOT NULL CHECK (special IN (0, 1)),
        PRIMARY KEY (store_id, product_id)
    ) STRICT;
    PRAGMA user_version = 1;
";

const ADD_IMPORTS: &str = "
    ALTER TABLE workspace ADD COLUMN imports TEXT NOT NULL DEFAULT '{}';
    PRAGMA user_version = 2;
";

const ADD_HISTORY: &str = "
    CREATE TABLE history (
        id INTEGER PRIMARY KEY,
        saved_at INTEGER NOT NULL DEFAULT (unixepoch()),
        reason TEXT NOT NULL,
        delivery TEXT NOT NULL,
        packs INTEGER NOT NULL,
        pending INTEGER NOT NULL,
        snapshot TEXT NOT NULL
    ) STRICT;
    PRAGMA user_version = 3;
";

const ADD_LAYOUTS: &str = "
    CREATE TABLE print_layouts (
        list TEXT PRIMARY KEY,
        settings TEXT NOT NULL
    ) STRICT;
    PRAGMA user_version = 4;
";

const ADD_LISTS: &str = "
    ALTER TABLE workspace ADD COLUMN lists TEXT NOT NULL DEFAULT '[]';
    ALTER TABLE products ADD COLUMN lists TEXT NOT NULL DEFAULT '[]';
    UPDATE products SET lists = CASE backroom WHEN 0 THEN '[1]' WHEN 1 THEN '[2]' END;
    ALTER TABLE products DROP COLUMN backroom;

    ALTER TABLE print_layouts RENAME TO old_layouts;
    CREATE TABLE print_layouts (
        list_id INTEGER PRIMARY KEY CHECK (list_id > 0),
        settings TEXT NOT NULL
    ) STRICT;
    INSERT INTO print_layouts (list_id, settings)
        SELECT CASE list WHEN 'Inside' THEN 1 WHEN 'Backroom' THEN 2 WHEN 'Master' THEN 3 ELSE 0 END,
               settings FROM old_layouts;
    DROP TABLE old_layouts;
    PRAGMA user_version = 5;
";

const ADD_SPECIALS_GROUP: &str = "
    ALTER TABLE stores ADD COLUMN specials_group TEXT;
    PRAGMA user_version = 6;
";

const MIGRATIONS: [&str; 6] = [
    SCHEMA,
    ADD_IMPORTS,
    ADD_HISTORY,
    ADD_LAYOUTS,
    ADD_LISTS,
    ADD_SPECIALS_GROUP,
];

fn sqlite_error(error: rusqlite::Error) -> String {
    format!("Local database error ({error})")
}

fn database_version(db: &Connection) -> Result<usize, String> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(sqlite_error)
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut db = Connection::open(path).map_err(sqlite_error)?;
        db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF;")
            .map_err(sqlite_error)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite_error)?;
        let version = database_version(&tx)?;
        let empty: bool = tx
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)",
                [],
                |row| row.get(0),
            )
            .map_err(sqlite_error)?;
        if version > MIGRATIONS.len() || (version == 0) != empty {
            return Err("Unrecognised or unsupported list database.".into());
        }
        for migration in &MIGRATIONS[version..] {
            tx.execute_batch(migration).map_err(sqlite_error)?;
        }
        if version < 5 {
            let lists = serde_json::to_string(&legacy_lists()).map_err(|e| e.to_string())?;
            tx.execute("UPDATE workspace SET lists = ?1", [lists])
                .map_err(sqlite_error)?;
        }
        if !empty && version < MIGRATIONS.len() {
            // A failed upgrade must leave the file readable by the previous version.
            read_workspace(&tx, MIGRATIONS.len())?;
        }
        tx.commit().map_err(sqlite_error)?;
        Ok(Self {
            db,
            backup_dir: path.with_file_name("backups"),
            revision: Cell::new(0),
        })
    }

    pub fn load(&self) -> Result<Option<Workspace>, String> {
        let tx = self.db.unchecked_transaction().map_err(sqlite_error)?;
        let (revision, workspace) = read_workspace(&tx, MIGRATIONS.len())?;
        tx.commit().map_err(sqlite_error)?;
        self.revision.set(revision);
        Ok((revision != 0).then_some(workspace))
    }

    // Layout preferences belong to this installation, independently of which
    // day is open. Adjusting a list never rewrites an order or its scan images.
    pub fn load_layouts(&self) -> Result<Layouts, String> {
        let mut layouts = Layouts::default();
        let mut lookup = self
            .db
            .prepare("SELECT list_id, settings FROM print_layouts")
            .map_err(sqlite_error)?;
        let rows = lookup
            .query_map([], |row| Ok((row.get(0)?, read_json(row, 1)?)))
            .map_err(sqlite_error)?;
        for row in rows {
            let (id, layout) = row.map_err(sqlite_error)?;
            *layouts.get_mut(id) = layout;
        }
        Ok(layouts)
    }

    pub fn save_layout(&self, id: i64, layout: Layout) -> Result<(), String> {
        let settings = serde_json::to_string(&layout).map_err(|e| e.to_string())?;
        self.db
            .execute(
                "INSERT INTO print_layouts (list_id, settings) VALUES (?1, ?2)
                 ON CONFLICT(list_id) DO UPDATE SET settings = excluded.settings",
                params![id, settings],
            )
            .map_err(sqlite_error)?;
        Ok(())
    }

    pub fn save(&mut self, workspace: &Workspace) -> Result<(), String> {
        self.write(workspace, None)
    }

    pub fn save_archived(&mut self, workspace: &Workspace, reason: &str) -> Result<(), String> {
        self.write(workspace, Some(reason))
    }

    fn write(&mut self, workspace: &Workspace, archive: Option<&str>) -> Result<(), String> {
        workspace.validate()?;
        let revision = self.revision.get();
        let imports = serde_json::to_string(&workspace.imports)
            .map_err(|e| format!("Could not save the import queue. {e}"))?;
        let lists = serde_json::to_string(&workspace.lists)
            .map_err(|e| format!("Could not save the lists. {e}"))?;
        // Lock before reading the previous order. Its archive and replacement commit together.
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite_error)?;
        if let Some(reason) = archive {
            let (current, previous) = read_workspace(&tx, MIGRATIONS.len())?;
            if current != revision {
                return Err(STALE.into());
            }
            if current != 0 {
                archive::insert(&tx, &previous, reason)?;
            }
        }
        let changed = tx
            .execute(
                "UPDATE workspace SET revision = revision + 1, delivery = ?1, sample = ?2,
                                      imports = ?3, lists = ?4
                 WHERE id = 1 AND revision = ?5",
                params![
                    workspace.delivery,
                    workspace.sample,
                    imports,
                    lists,
                    revision
                ],
            )
            .map_err(sqlite_error)?;
        if changed != 1 {
            return Err(STALE.into());
        }
        replace_catalogue_and_orders(&tx, workspace).map_err(sqlite_error)?;
        tx.commit().map_err(sqlite_error)?;
        self.revision.set(revision + 1);
        Ok(())
    }
}

fn read_workspace(tx: &Transaction<'_>, version: usize) -> Result<(i64, Workspace), String> {
    let (revision, workspace) = read_rows(tx, version).map_err(sqlite_error)?;
    workspace.validate()?;
    if revision == 0 && workspace != Workspace::default() {
        return Err("Unexpected data in an uninitialised list database.".into());
    }
    Ok((revision, workspace))
}

// Borrow SQLite's JSON text to avoid copying a whole queue of scan images.
fn read_json<T: serde::de::DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    serde_json::from_str(row.get_ref(index)?.as_str()?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(e))
    })
}

// Read all four tables in one consistent snapshot. Older backups stay read-only.
fn read_rows(tx: &Transaction<'_>, version: usize) -> rusqlite::Result<(i64, Workspace)> {
    let metadata = match version {
        1 => "SELECT revision, delivery, sample, '{}' FROM workspace WHERE id = 1",
        2..=4 => "SELECT revision, delivery, sample, imports FROM workspace WHERE id = 1",
        _ => "SELECT revision, delivery, sample, imports, lists FROM workspace WHERE id = 1",
    };
    let (revision, delivery, sample, imports, lists) = tx.query_row(metadata, [], |row| {
        let lists = if version < 5 {
            legacy_lists()
        } else {
            read_json(row, 4)?
        };
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            read_json(row, 3)?,
            lists,
        ))
    })?;
    let store_rows = if version < 6 {
        "SELECT id, name, NULL FROM stores ORDER BY position"
    } else {
        "SELECT id, name, specials_group FROM stores ORDER BY position"
    };
    let stores = tx
        .prepare(store_rows)?
        .query_map([], |row| {
            Ok(Store {
                id: row.get(0)?,
                name: row.get(1)?,
                specials_group: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let product_rows = if version < 5 {
        "SELECT id, name, CASE backroom WHEN 0 THEN '[1]' WHEN 1 THEN '[2]' END
         FROM products ORDER BY position"
    } else {
        "SELECT id, name, lists FROM products ORDER BY position"
    };
    let products = tx
        .prepare(product_rows)?
        .query_map([], |row| {
            Ok(Product {
                id: row.get(0)?,
                name: row.get(1)?,
                lists: read_json(row, 2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let orders = tx
        .prepare("SELECT store_id, product_id, quantity, special FROM orders")?
        .query_map([], |row| {
            let key = (row.get(0)?, row.get(1)?);
            let order = Order {
                quantity: row.get(2)?,
                special: row.get(3)?,
            };
            Ok((key, order))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok((
        revision,
        Workspace {
            delivery,
            sample,
            lists,
            stores,
            products,
            orders,
            imports,
        },
    ))
}

fn replace_catalogue_and_orders(
    tx: &Transaction<'_>,
    workspace: &Workspace,
) -> rusqlite::Result<()> {
    tx.execute_batch("DELETE FROM orders; DELETE FROM products; DELETE FROM stores;")?;
    let mut stores = tx.prepare(
        "INSERT INTO stores (id, position, name, specials_group) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (position, store) in workspace.stores.iter().enumerate() {
        stores.execute(params![
            store.id,
            position,
            store.name,
            store.specials_group
        ])?;
    }
    let mut products =
        tx.prepare("INSERT INTO products (id, position, name, lists) VALUES (?1, ?2, ?3, ?4)")?;
    for (position, product) in workspace.products.iter().enumerate() {
        let lists = serde_json::to_string(&product.lists)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        products.execute(params![product.id, position, product.name, lists])?;
    }
    let mut orders = tx.prepare(
        "INSERT INTO orders (store_id, product_id, quantity, special) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (&(store, product), order) in &workspace.orders {
        orders.execute(params![store, product, order.quantity, order.special])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
