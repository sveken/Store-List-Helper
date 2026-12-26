use super::{
    MIGRATIONS, STALE, Storage, Workspace, database_version, read_workspace, sqlite_error,
};
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

impl Storage {
    pub fn backups(&self) -> Result<Vec<PathBuf>, String> {
        list_files(&self.backup_dir).map_err(|e| format!("Cannot list files in data/backups. {e}"))
    }

    pub fn create_backup(&self) -> Result<PathBuf, String> {
        // Pin the source to the same revision this window has on screen.
        let tx = self.db.unchecked_transaction().map_err(sqlite_error)?;
        let (revision, stamp): (i64, String) = tx
            .query_row(
                "SELECT revision, strftime('%Y-%m-%d_%H-%M-%f', 'now', 'localtime')
                 FROM workspace WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(sqlite_error)?;
        if revision != self.revision.get() {
            return Err(STALE.into());
        }
        if revision == 0 {
            return Err("Save an order before making a backup.".into());
        }
        let path = reserve_file(&self.backup_dir, &stamp)
            .map_err(|e| format!("Cannot create a file in data/backups. {e}"))?;
        let copied = tx.backup(MAIN_DB, &path, None).map_err(sqlite_error);
        drop(tx);
        if let Err(error) = copied.and_then(|()| Self::read_backup(&path)) {
            if let Err(cleanup) = fs::remove_file(&path) {
                return Err(format!(
                    "Backup failed. {error} Could not remove the incomplete file {}. {cleanup}",
                    path.display()
                ));
            }
            return Err(format!("Backup failed. {error}"));
        }
        Ok(path)
    }

    pub fn read_backup(path: &Path) -> Result<Workspace, String> {
        // Only import validated data. Never attach the other file to the live connection,
        // run its migrations, or copy its SQL objects into the working database.
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut db = Connection::open_with_flags(path, flags).map_err(sqlite_error)?;
        db.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA query_only = ON;")
            .map_err(sqlite_error)?;
        let tx = db.transaction().map_err(sqlite_error)?;
        let version = database_version(&tx)?;
        if !(1..=MIGRATIONS.len()).contains(&version) {
            return Err("Unrecognised or unsupported backup version.".into());
        }
        if !known_schema(&tx, version).map_err(sqlite_error)? {
            return Err("This file does not match a Store List Helper backup.".into());
        }
        let check: String = tx
            .query_row("PRAGMA quick_check(1)", [], |row| row.get(0))
            .map_err(sqlite_error)?;
        if check != "ok" {
            return Err("This backup appears to be damaged. Try another copy.".into());
        }
        let (revision, data) = read_workspace(&tx, version)?;
        if revision == 0 {
            return Err("This backup has no saved order.".into());
        }
        data.imports.verify_pages()?;
        Ok(data)
    }
}

// Compare definitions as text before querying any application table. This rules out
// substituted views, virtual tables, generated expressions and unexpected triggers.
fn known_schema(db: &Connection, version: usize) -> rusqlite::Result<bool> {
    fn definitions(db: &Connection) -> rusqlite::Result<Vec<String>> {
        db.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name")?
            .query_map([], |row| row.get(0))?
            .collect()
    }
    let expected = Connection::open_in_memory()?;
    for migration in &MIGRATIONS[..version] {
        expected.execute_batch(migration)?;
    }
    Ok(definitions(db)? == definitions(&expected)?)
}

fn list_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("db"))
        {
            files.push(path);
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}

// SQLite's backup API can overwrite a destination. Reserve a new name exclusively first.
fn reserve_file(dir: &Path, stamp: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut path = dir.join(format!("workspace-{stamp}.db"));
    let mut suffix = 1;
    loop {
        match fs::File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = dir.join(format!("workspace-{stamp}-{suffix}.db"));
                suffix += 1;
            }
            Err(e) => return Err(e),
        }
    }
}
