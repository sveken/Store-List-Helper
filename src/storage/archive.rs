use super::{Storage, Workspace, read_json, sqlite_error};
use rusqlite::{Transaction, params};

pub(crate) struct Run {
    pub id: i64,
    pub saved_at: String,
    pub reason: String,
    pub delivery: String,
    pub packs: u64,
    pub pending: usize,
}

pub(super) fn insert(tx: &Transaction<'_>, data: &Workspace, reason: &str) -> Result<(), String> {
    let snapshot = serde_json::to_string(data)
        .map_err(|e| format!("Could not save the previous order in history. {e}"))?;
    let packs: u64 = data.orders.values().map(|o| u64::from(o.quantity)).sum();
    tx.execute(
        "INSERT INTO history (reason, delivery, packs, pending, snapshot)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            reason,
            data.delivery,
            packs,
            data.imports.pending.len(),
            snapshot
        ],
    )
    .map_err(sqlite_error)?;
    Ok(())
}

impl Storage {
    pub fn delivery_dates(&self) -> Result<[String; 2], String> {
        self.db
            .query_row(
                "SELECT strftime('%d/%m/%Y', 'now', 'localtime'),
                    strftime('%d/%m/%Y', 'now', 'localtime', '+1 day')",
                [],
                |row| Ok([row.get(0)?, row.get(1)?]),
            )
            .map_err(sqlite_error)
    }

    pub fn history(&self) -> Result<Vec<Run>, String> {
        // The snapshot can include scanned images. Only read it for a selected run.
        self.db
            .prepare(
                "SELECT id, strftime('%d/%m/%Y %H:%M:%S', saved_at, 'unixepoch', 'localtime'), reason, delivery, packs, pending
                 FROM history ORDER BY id DESC",
            )
            .map_err(sqlite_error)?
            .query_map([], |row| {
                Ok(Run {
                    id: row.get(0)?,
                    saved_at: row.get(1)?,
                    reason: row.get(2)?,
                    delivery: row.get(3)?,
                    packs: row.get(4)?,
                    pending: row.get(5)?,
                })
            })
            .map_err(sqlite_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(sqlite_error)
    }

    pub fn archived_order(&self, id: i64) -> Result<Workspace, String> {
        let data: Workspace = self
            .db
            .query_row("SELECT snapshot FROM history WHERE id = ?1", [id], |row| {
                read_json(row, 0)
            })
            .map_err(sqlite_error)?;
        data.validate()?;
        data.imports.verify_pages()?;
        Ok(data)
    }
}
