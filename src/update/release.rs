use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use self_update::ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use self_update::ureq::{Agent, Body, http};
use semver::Version;
use serde::Deserialize;

const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/sveken/Store-List-Helper/releases/latest";
const ASSET_BASE_URL: &str = "https://github.com/sveken/Store-List-Helper/releases/download";
const MAX_RELEASE_BYTES: u64 = 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;
const MAX_NOTES_CHARS: usize = 4_000;
const NETWORK_ERROR: &str = "Could not reach GitHub. Check your internet connection and try again.";
const CANCELLED: &str = "Update download cancelled.";
const SIZE_MISMATCH: &str = "The downloaded file size does not match the GitHub release.";

#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub notes: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    state: String,
    size: u64,
}

pub fn check() -> Result<Option<Release>, String> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("valid package version");
    let response = get(
        LATEST_RELEASE_URL,
        "application/vnd.github+json",
        Duration::from_secs(15),
        "GitHub could not find a published release.",
    )?;
    select_release(response.into_body().into_reader(), &current)
}

pub fn download(
    release: &Release,
    cancel: &AtomicBool,
    received: &AtomicU64,
) -> Result<Vec<u8>, String> {
    received.store(0, Ordering::Relaxed);
    check_cancelled(cancel)?;
    if !is_stable(&release.version) || !(1..=MAX_ASSET_BYTES).contains(&release.size) {
        return Err("The GitHub release metadata is invalid.".to_owned());
    }

    let response = get(
        &asset_url(&release.version),
        "application/octet-stream",
        Duration::from_secs(120),
        "The update file is no longer available on GitHub. Check for updates again.",
    );
    check_cancelled(cancel)?;
    let response = response?;
    if let Some(length) = response.headers().get(http::header::CONTENT_LENGTH)
        && length.to_str().ok().and_then(|value| value.parse().ok()) != Some(release.size)
    {
        return Err(SIZE_MISMATCH.to_owned());
    }

    read_archive(
        response.into_body().into_reader(),
        release.size,
        cancel,
        received,
    )
}

pub fn filename(version: &Version) -> String {
    format!("StoreListHelper-{version}-windows-x64.zip")
}

fn asset_url(version: &Version) -> String {
    format!("{ASSET_BASE_URL}/v{version}/{}", filename(version))
}

fn get(
    url: &str,
    accept: &str,
    timeout: Duration,
    not_found: &str,
) -> Result<http::Response<Body>, String> {
    let idle_timeout = Some(Duration::from_secs(10));
    let config = Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("StoreListHelper")
        .timeout_global(Some(timeout))
        .timeout_resolve(idle_timeout)
        .timeout_connect(idle_timeout)
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(idle_timeout)
        .build();
    let response = Agent::new_with_config(config)
        .get(url)
        .header(http::header::ACCEPT, accept)
        .header(http::header::ACCEPT_ENCODING, "identity")
        .call()
        .map_err(|_| NETWORK_ERROR.to_owned())?;
    check_status(response.status(), response.headers(), not_found)?;
    Ok(response)
}

fn check_status(
    status: http::StatusCode,
    headers: &http::HeaderMap,
    not_found: &str,
) -> Result<(), String> {
    use http::StatusCode;

    let rate_limited = status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && (headers
                .get("x-ratelimit-remaining")
                .is_some_and(|remaining| remaining == "0")
                || headers.contains_key(http::header::RETRY_AFTER)));
    match status {
        StatusCode::OK => Ok(()),
        StatusCode::NOT_FOUND => Err(not_found.to_owned()),
        _ if rate_limited => {
            Err("GitHub's update rate limit was reached. Try again later.".to_owned())
        }
        status => Err(format!("GitHub returned HTTP {status}. Try again later.")),
    }
}

fn select_release(body: impl Read, current: &Version) -> Result<Option<Release>, String> {
    let mut bytes = Vec::new();
    body.take(MAX_RELEASE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "The GitHub release information could not be read. Try again.".to_owned())?;
    if bytes.len() as u64 > MAX_RELEASE_BYTES {
        return Err("The GitHub release information is too large.".to_owned());
    }

    let release: GitHubRelease = serde_json::from_slice(&bytes)
        .map_err(|_| "GitHub returned invalid release information.".to_owned())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version = release
        .tag_name
        .strip_prefix('v')
        .and_then(|tag| Version::parse(tag).ok())
        .filter(is_stable)
        .ok_or_else(|| "The latest GitHub release has an invalid version tag.".to_owned())?;
    if version.cmp_precedence(current).is_le() {
        return Ok(None);
    }

    let filename = filename(&version);
    let mut matching = release
        .assets
        .into_iter()
        .filter(|asset| asset.name == filename);
    let asset = matching
        .next()
        .filter(|asset| asset.state == "uploaded" && (1..=MAX_ASSET_BYTES).contains(&asset.size))
        .filter(|_| matching.next().is_none())
        .ok_or_else(|| format!("GitHub has no valid {filename} file for this release."))?;

    let notes = release
        .body
        .unwrap_or_default()
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .take(MAX_NOTES_CHARS)
        .collect();
    Ok(Some(Release {
        version,
        notes,
        size: asset.size,
    }))
}

fn is_stable(version: &Version) -> bool {
    version.pre.is_empty() && version.build.is_empty()
}

fn check_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.to_owned());
    }
    Ok(())
}

fn read_archive(
    body: impl Read,
    size: u64,
    cancel: &AtomicBool,
    received: &AtomicU64,
) -> Result<Vec<u8>, String> {
    let mut reader = body.take(size + 1);
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size as usize)
        .map_err(|_| "There is not enough memory to download the update.".to_owned())?;
    let mut buffer = [0; 16 * 1024];
    loop {
        check_cancelled(cancel)?;
        let amount = reader.read(&mut buffer);
        check_cancelled(cancel)?;
        let amount =
            amount.map_err(|_| "The update download was interrupted. Try again.".to_owned())?;
        if amount == 0 {
            break;
        }
        if (bytes.len() + amount) as u64 > size {
            return Err(SIZE_MISMATCH.to_owned());
        }
        bytes.extend_from_slice(&buffer[..amount]);
        received.store(bytes.len() as u64, Ordering::Relaxed);
    }
    if bytes.len() as u64 != size {
        return Err(SIZE_MISMATCH.to_owned());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
