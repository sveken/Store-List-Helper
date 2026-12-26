use std::io::{self, Cursor};

use serde_json::{Value, json};

use super::*;

fn asset() -> Value {
    json!({
        "name": "StoreListHelper-0.5.1-windows-x64.zip",
        "state": "uploaded",
        "size": 8000,
        "browser_download_url": "https://example.com/untrusted.zip"
    })
}

fn latest() -> Value {
    json!({
        "tag_name": "v0.5.1",
        "draft": false,
        "prerelease": false,
        "body": "Release notes",
        "assets": [asset()]
    })
}

fn select(value: &Value) -> Result<Option<Release>, String> {
    select_release(
        serde_json::to_vec(value).unwrap().as_slice(),
        &Version::new(0, 5, 0),
    )
}

#[test]
fn selects_newer_stable_x64_release_and_derives_the_download_url() {
    let mut value = latest();
    value["assets"].as_array_mut().unwrap().push(json!({
        "name": "StoreListHelper-0.5.1-windows-arm64.zip",
        "state": "uploaded",
        "size": 9876
    }));
    let release = select(&value).unwrap().unwrap();

    assert_eq!(release.version, Version::new(0, 5, 1));
    assert_eq!(release.notes, "Release notes");
    assert_eq!(release.size, 8000);
    assert_eq!(
        asset_url(&release.version),
        "https://github.com/sveken/Store-List-Helper/releases/download/v0.5.1/StoreListHelper-0.5.1-windows-x64.zip"
    );
}

#[test]
fn skips_old_equal_draft_and_prerelease_entries() {
    for (tag, draft, prerelease) in [
        ("v0.4.9", false, false),
        ("v0.5.0", false, false),
        ("v0.5.1", true, false),
        ("v0.5.1-rc.1", false, true),
    ] {
        let mut value = latest();
        value["tag_name"] = json!(tag);
        value["draft"] = json!(draft);
        value["prerelease"] = json!(prerelease);
        value["assets"] = json!([]);
        assert!(select(&value).unwrap().is_none());
    }
}

#[test]
fn requires_a_strict_stable_tag() {
    for tag in ["0.5.1", "v0.5", "v0.05.1", "v0.5.1+build", "v0.5.1-rc.1"] {
        let mut value = latest();
        value["tag_name"] = json!(tag);
        assert!(select(&value).unwrap_err().contains("version tag"), "{tag}");
    }
}

#[test]
fn requires_exactly_one_uploaded_asset_within_the_size_limit() {
    let mut pending = asset();
    pending["state"] = json!("starter");
    let mut kind = asset();
    kind["name"] = json!("StoreListHelper-0.5.1-windows-x64.exe");
    let mut empty = asset();
    empty["size"] = json!(0);
    let mut oversized = asset();
    oversized["size"] = json!(MAX_ASSET_BYTES + 1);

    let mut value = latest();
    for assets in [
        vec![],
        vec![pending],
        vec![kind],
        vec![empty],
        vec![oversized],
        vec![asset(), asset()],
    ] {
        value["assets"] = json!(assets);
        let error = select(&value).unwrap_err();
        assert!(error.contains("StoreListHelper-0.5.1-windows-x64.zip"));
    }

    value["assets"] = json!([asset()]);
    value["assets"][0]["size"] = json!(MAX_ASSET_BYTES);
    assert_eq!(select(&value).unwrap().unwrap().size, MAX_ASSET_BYTES);
}

#[test]
fn rejects_excessive_metadata_and_bounds_plain_text_notes() {
    let error = select_release(io::repeat(b' '), &Version::new(0, 5, 0)).unwrap_err();
    assert!(error.contains("too large"));

    let mut value = latest();
    value["body"] = json!(format!("## Changes\r\n\0{}", "☺".repeat(MAX_NOTES_CHARS)));
    let notes = select(&value).unwrap().unwrap().notes;
    assert!(notes.starts_with("## Changes\n☺"));
    assert_eq!(notes.chars().count(), MAX_NOTES_CHARS);
}

#[test]
fn reports_github_rate_limits_and_missing_releases() {
    let mut headers = http::HeaderMap::new();
    let not_found = "GitHub could not find a published release.";
    assert_eq!(
        check_status(http::StatusCode::NOT_FOUND, &headers, not_found).unwrap_err(),
        not_found
    );
    assert!(
        check_status(http::StatusCode::TOO_MANY_REQUESTS, &headers, not_found)
            .unwrap_err()
            .contains("rate limit")
    );
    assert!(
        check_status(http::StatusCode::FORBIDDEN, &headers, not_found)
            .unwrap_err()
            .contains("HTTP 403")
    );
    headers.insert("x-ratelimit-remaining", http::HeaderValue::from_static("0"));
    assert!(
        check_status(http::StatusCode::FORBIDDEN, &headers, not_found)
            .unwrap_err()
            .contains("rate limit")
    );
}

#[test]
fn streams_exactly_the_advertised_bytes() {
    let cancel = AtomicBool::new(false);
    let progress = AtomicU64::new(0);
    let archive = b"archive contents";
    let size = archive.len() as u64;
    assert_eq!(
        read_archive(&archive[..], size, &cancel, &progress).unwrap(),
        archive
    );
    assert_eq!(progress.load(Ordering::Relaxed), size);

    for expected in [size - 1, size + 1] {
        progress.store(0, Ordering::Relaxed);
        assert_eq!(
            read_archive(&archive[..], expected, &cancel, &progress).unwrap_err(),
            SIZE_MISMATCH
        );
        assert!(progress.load(Ordering::Relaxed) <= expected);
    }
}

#[test]
fn honours_cancellation_before_the_request_and_during_streaming() {
    let cancel = AtomicBool::new(true);
    let progress = AtomicU64::new(12);
    let release = select(&latest()).unwrap().unwrap();
    assert_eq!(
        download(&release, &cancel, &progress).unwrap_err(),
        CANCELLED
    );
    assert_eq!(progress.load(Ordering::Relaxed), 0);

    struct CancelOnRead<'a>(&'a AtomicBool);

    impl Read for CancelOnRead<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.store(true, Ordering::Relaxed);
            Err(io::Error::from(io::ErrorKind::ConnectionReset))
        }
    }

    cancel.store(false, Ordering::Relaxed);
    let partial = Cursor::new(b"part").chain(CancelOnRead(&cancel));
    assert_eq!(
        read_archive(partial, 8, &cancel, &progress).unwrap_err(),
        CANCELLED
    );
    assert_eq!(progress.load(Ordering::Relaxed), 4);
}
