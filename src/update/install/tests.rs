use super::*;
use crate::sample;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};
use zipsign_api::{SigningKey, sign::copy_and_sign_zip};

fn next() -> Version {
    let mut version = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    version.patch += 1;
    version
}

fn package(exe: &[u8], extra: Option<&str>) -> (Vec<u8>, [u8; 32]) {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let name = release::filename(&next());
    let prefix = name.trim_end_matches(".zip");
    for file in FILES.iter().copied().chain(extra) {
        zip.start_file(format!("{prefix}/{file}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(if file == EXE { exe } else { b"updated" })
            .unwrap();
    }
    let mut input = zip.finish().unwrap();
    input.set_position(0);
    let mut output = Cursor::new(Vec::new());
    let key = SigningKey::from_bytes(&[17; 32]);
    let public = key.verifying_key().to_bytes();
    copy_and_sign_zip(&mut input, &mut output, &[key], Some(name.as_bytes())).unwrap();
    (output.into_inner(), public)
}

fn pending(root: &Path) -> Pending {
    let (bytes, key) = package(b"new exe", None);
    Pending::stage(root, &next(), &bytes, &key).unwrap()
}

#[test]
fn late_cancel_or_unsaved_work_discards_an_already_prepared_download() {
    use crate::update::{Progress, Status, Updater};
    use std::sync::{Arc, mpsc};

    let folder = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let mut updater = Updater::new(folder.path(), tx);
    updater.set_automatic(false);
    for (cancel, safe) in [(true, true), (false, false), (false, true)] {
        let package = pending(folder.path());
        let stage = package.0.path().to_owned();
        let job = std::thread::spawn(move || Ok(package));
        let start = std::time::Instant::now();
        while !job.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        updater.status = Status::Downloading {
            release: release::Release {
                version: next(),
                notes: String::new(),
                size: 100,
            },
            progress: Arc::new(Progress::default()),
            job,
        };
        if cancel {
            updater.cancel();
        }
        updater.poll(safe);
        if cancel || !safe {
            assert!(rx.try_recv().is_err());
            assert!(!stage.exists());
        } else {
            assert!(matches!(updater.status, Status::Restarting));
            assert_eq!(rx.try_recv().unwrap().0.path(), stage);
        }
    }
}

#[test]
#[ignore = "requires the ZIP built by scripts/package.ps1"]
fn packaged_zip_matches_updater() {
    let name = release::filename(&Version::parse(env!("CARGO_PKG_VERSION")).unwrap());
    let zip = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("dist")
        .join(&name);
    let output = tempfile::tempdir().unwrap();
    if std::env::var_os("SLH_VERIFY_SIGNED_PACKAGE").is_some() {
        self_update::verify_signature(&zip, &[*KEY]).unwrap();
    }
    let prefix = name.trim_end_matches(".zip");
    unpack(File::open(&zip).unwrap(), output.path(), prefix).unwrap();
    let built = zip.parent().unwrap().join(prefix);
    for file in FILES {
        let same =
            fs::read(built.join(file)).unwrap() == fs::read(output.path().join(file)).unwrap();
        assert!(same, "Incorrect archive member {file}");
    }
}

fn workspace(root: &Path) -> PathBuf {
    let data = root.join("data");
    fs::create_dir(&data).unwrap();
    let mut db = Storage::open(&data.join("workspace.db")).unwrap();
    db.save(&sample::workspace()).unwrap();
    fs::write(root.join("README.md"), "old guide").unwrap();
    fs::write(root.join("personal.file"), "leave alone").unwrap();
    data
}

#[test]
fn only_trusted_archives_for_the_exact_next_version_and_known_paths_are_accepted() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let (mut bytes, key) = package(b"new exe", None);
    let version = next();
    assert!(Pending::stage(root, &version, &bytes, KEY).is_err());
    assert!(Pending::stage(root, &version, b"unsigned", &key).is_err());
    let mut other_version = version.clone();
    other_version.patch += 1;
    assert!(Pending::stage(root, &other_version, &bytes, &key).is_err());
    let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
    assert!(Pending::stage(root, &current, &bytes, &key).is_err());
    bytes[120] ^= 1;
    assert!(Pending::stage(root, &version, &bytes, &key).is_err());
    for extra in ["data/workspace.db", "../outside"] {
        let (bytes, key) = package(b"new exe", Some(extra));
        assert!(Pending::stage(root, &version, &bytes, &key).is_err());
    }
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn update_stops_with_another_window_or_failed_backup() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let data = workspace(root);
    fs::write(root.join(EXE), "old exe").unwrap();
    let first = Session::open(&data).unwrap();
    let second = Session::open(&data).unwrap();
    assert!(
        first
            .finish(pending(root), |_| panic!("must not restart"))
            .is_err()
    );
    assert!(!data.join("backups").exists());
    fs::write(data.join("backups"), "not a directory").unwrap();
    assert!(
        second
            .finish(pending(root), |_| panic!("must not restart"))
            .is_err()
    );
    assert_eq!(fs::read(root.join(EXE)).unwrap(), b"old exe");
    assert_eq!(fs::read(root.join("README.md")).unwrap(), b"old guide");
}

#[test]
fn locked_executable_or_failed_restart_restores_all_replaced_files() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let data = workspace(root);
    fs::write(root.join(EXE), "old exe").unwrap();
    let lock = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(root.join(EXE))
        .unwrap();
    let session = Session::open(&data).unwrap();
    assert!(session.finish(pending(root), |_| panic!("locked")).is_err());
    drop(lock);
    assert_eq!(fs::read(root.join("README.md")).unwrap(), b"old guide");
    assert!(!root.join("LICENSE").exists());
    let error = Session::open(&data)
        .unwrap()
        .finish(pending(root), |exe| {
            assert_eq!(fs::read(exe)?, b"new exe");
            Err(io::Error::other("cannot launch"))
        })
        .unwrap_err();
    assert!(error.contains("cannot launch"));
    assert_eq!(fs::read(root.join(EXE)).unwrap(), b"old exe");
    assert_eq!(fs::read(root.join("README.md")).unwrap(), b"old guide");
    assert!(!root.join("LICENSE").exists());
    assert_eq!(
        fs::read(root.join("personal.file")).unwrap(),
        b"leave alone"
    );
    assert_eq!(
        Storage::open(&data.join("workspace.db"))
            .unwrap()
            .load()
            .unwrap(),
        Some(sample::workspace())
    );
}

// Run this test again from a disposable copy, so the image being replaced is
// really running on Windows. The replacement must start from the original path.
#[test]
fn windows_updates_a_running_copy_and_relaunches() {
    let exe = env::current_exe().unwrap();
    const PHASE: &str = "SLH_TEST_RESTART_PHASE";
    let test = "update::install::tests::windows_updates_a_running_copy_and_relaunches";
    if exe.file_name() == Some(EXE.as_ref()) {
        let root = exe.parent().unwrap();
        let data = root.join("data");
        let session = Session::open(&data).unwrap();
        match env::var(PHASE).as_deref() {
            Ok("install") => {
                let (bytes, key) = package(&fs::read(&exe).unwrap(), None);
                let staged = Pending::stage(root, &next(), &bytes, &key).unwrap();
                let mut child = None;
                session
                    .finish(staged, |path| {
                        child = Some(
                            Command::new(path)
                                .args(["--exact", test])
                                .env(PHASE, "verify")
                                .spawn()?,
                        );
                        Ok(())
                    })
                    .unwrap();
                assert!(child.unwrap().wait().unwrap().success());
            }
            Ok("verify") => {
                let db = Storage::open(&data.join("workspace.db")).unwrap();
                assert_eq!(db.load().unwrap(), Some(sample::workspace()));
                let backups = db.backups().unwrap();
                assert_eq!(backups.len(), 1);
                assert_eq!(
                    Storage::read_backup(&backups[0]).unwrap(),
                    sample::workspace()
                );
                assert_eq!(fs::read(root.join("docs/guide.md")).unwrap(), b"updated");
                fs::write(root.join("restarted"), b"ok").unwrap();
            }
            _ => panic!("Unknown test phase"),
        }
        return;
    }

    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let data = workspace(root);
    let before = fs::read(data.join("workspace.db")).unwrap();
    let copy = root.join(EXE);
    fs::copy(exe, &copy).unwrap();
    let output = Command::new(&copy)
        .args(["--exact", test, "--nocapture"])
        .env(PHASE, "install")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(root.join("restarted")).unwrap(), b"ok");
    assert_eq!(fs::read(data.join("workspace.db")).unwrap(), before);
    assert_eq!(
        fs::read(root.join("personal.file")).unwrap(),
        b"leave alone"
    );
    let original = fs::read_dir(root)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("previous-"))
        .unwrap()
        .path();
    assert_eq!(fs::read(original.join("README.md")).unwrap(), b"old guide");
    assert!(original.join(EXE).is_file());
}
