use super::release;
use crate::storage::Storage;
use semver::Version;
use std::{
    env,
    fs::{self, File, TryLockError},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::TempDir;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ};

const EXE: &str = "StoreListHelper.exe";
const KEY: &[u8; 32] = include_bytes!("../../assets/release.pub");
// Only these distribution files can be replaced. Install the executable last.
const FILES: &[&str] = &[
    "LICENSE",
    "ThirdPartyNotices.txt",
    "README.md",
    "docs/guide.md",
    "docs/order-sheet.jpg",
    "docs/print-preview.jpg",
    EXE,
];

pub struct Pending(TempDir);

impl Pending {
    /// Verify and unpack on the download thread, before asking the editor to close.
    pub fn prepare(version: &Version, bytes: &[u8]) -> Result<Self, String> {
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        if exe.file_name() != Some(EXE.as_ref()) {
            return Err(format!(
                "Restore the program name to {EXE} before updating."
            ));
        }
        Self::stage(exe.parent().unwrap(), version, bytes, KEY)
    }

    fn stage(root: &Path, version: &Version, bytes: &[u8], key: &[u8; 32]) -> Result<Self, String> {
        let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("valid package version");
        if !version.pre.is_empty() || !version.build.is_empty() || version <= &current {
            return Err("Only a newer stable release can be installed.".into());
        }
        let dir = tempfile::Builder::new()
            .prefix(".slh-update-")
            .tempdir_in(root)
            .map_err(|e| format!("Cannot stage the update beside the program. {e}"))?;
        let name = release::filename(version);
        let path = dir.path().join(&name);
        fs::write(&path, bytes).map_err(|e| format!("Cannot save the update. {e}"))?;
        // Keep the archive open without write/delete sharing from verification through extraction.
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .map_err(|e| format!("Cannot read the download. {e}"))?;
        self_update::verify_signature(&path, &[*key]).map_err(|_| {
            "The update signature is missing or invalid. Nothing was installed.".to_string()
        })?;
        unpack(file, dir.path(), name.trim_end_matches(".zip"))
            .map_err(|e| format!("Cannot unpack the update. {e}"))?;
        Ok(Self(dir))
    }
}

fn unpack(file: File, dest: &Path, prefix: &str) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(file)?;
    if archive.len() != FILES.len() {
        return Err(io::Error::other("Unexpected package contents."));
    }
    fs::create_dir(dest.join("docs"))?;
    let mut remaining = 128 * 1024 * 1024;
    for name in FILES {
        let member = archive.by_name(&format!("{prefix}/{name}"))?;
        let size = member.size();
        if !member.is_file() || size == 0 || size > remaining {
            return Err(io::Error::other(format!("Invalid package file {name}.")));
        }
        let mut output = File::create_new(dest.join(name))?;
        if io::copy(&mut member.take(size + 1), &mut output)? != size {
            return Err(io::Error::other(format!("Incomplete package file {name}.")));
        }
        output.sync_all()?;
        remaining -= size;
    }
    Ok(())
}

// Normal windows can coexist. An upgrade needs exclusive access to this copy
// from the last database backup until the replacement process is started.
pub struct Session {
    data: PathBuf,
    lock: File,
}

impl Session {
    pub fn open(data: &Path) -> Result<Self, String> {
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data.join("running.lock"))
            .map_err(|e| format!("Cannot open the workspace lock. {e}"))?;
        // A freshly spawned replacement can run before its parent has returned from spawn().
        for _ in 0..20 {
            match lock.try_lock_shared() {
                Ok(()) => {
                    return Ok(Self {
                        data: data.to_owned(),
                        lock,
                    });
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(format!("Cannot lock the workspace. {e}")),
            }
        }
        Err("An update is in progress. Try opening Store List Helper again shortly.".into())
    }

    pub fn install(self, pending: Pending) -> Result<(), String> {
        self.finish(pending, |exe| Command::new(exe).spawn().map(|_| ()))
    }

    fn finish(
        self,
        pending: Pending,
        launch: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), String> {
        self.lock.unlock().map_err(|e| e.to_string())?;
        self.lock.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => {
                "Update cancelled. Close all other Store List Helper windows and try again."
                    .to_owned()
            }
            TryLockError::Error(e) => format!("Cannot lock the workspace for updating. {e}"),
        })?;
        let root = self.data.parent().unwrap();
        let db_path = self.data.join("workspace.db");
        if !db_path.is_file() {
            return Err("Update stopped because the workspace database is missing.".into());
        }
        {
            let db = Storage::open(&db_path)?;
            db.load()?;
            db.create_backup()
                .map_err(|e| format!("Update stopped. {e}"))?;
        }
        replace_files(root, pending.0.path(), launch)
    }
}

fn check_destination(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(m)
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || (if directory { !m.is_dir() } else { !m.is_file() }) =>
        {
            Err(io::Error::other(format!(
                "Unsafe update destination {}.",
                path.display()
            )))
        }
        Ok(_) => Ok(true),
    }
}

fn replace_files(
    root: &Path,
    stage: &Path,
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let previous = tempfile::Builder::new()
        .prefix(&format!("previous-{}-", env!("CARGO_PKG_VERSION")))
        .tempdir_in(root)
        .map_err(|e| format!("Cannot create a recovery folder. {e}"))?;
    let mut moved = Vec::new();
    let result = (|| -> io::Result<()> {
        if !check_destination(&root.join("docs"), true)? {
            fs::create_dir(root.join("docs"))?;
        }
        fs::create_dir(previous.path().join("docs"))?;
        for name in FILES {
            let target = root.join(name);
            let existed = check_destination(&target, false)?;
            if existed {
                fs::rename(&target, previous.path().join(name))?;
            } else if *name == EXE {
                return Err(io::Error::other("The original program is missing."));
            }
            moved.push((name, existed));
            // Windows permits renaming our running image to an unused name.
            // Never overwrite the mapped executable or copy into it in place.
            fs::rename(stage.join(name), target)?;
        }
        launch(&root.join(EXE))
    })();
    if let Err(error) = result {
        let mut errors = Vec::new();
        for (name, existed) in moved.into_iter().rev() {
            let target = root.join(name);
            let restore = if existed {
                fs::rename(previous.path().join(name), target)
            } else {
                fs::remove_file(target)
            };
            if let Err(e) = restore
                && (existed || e.kind() != io::ErrorKind::NotFound)
            {
                errors.push(format!("{name} ({e})"));
            }
        }
        if !errors.is_empty() {
            return Err(format!(
                "Update failed. {error} Restore {} from {}.",
                errors.join(", "),
                previous.keep().display()
            ));
        }
        return Err(format!(
            "Update failed. The original program is still installed. {error}"
        ));
    }
    // Keep the old program files alongside the independent database backup.
    let _ = previous.keep();
    Ok(())
}

#[cfg(test)]
mod tests;
