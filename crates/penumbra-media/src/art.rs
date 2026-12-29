//! The album art cache.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use percent_encoding::percent_decode_str;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{TlsConfig, TlsProvider};

use crate::error::ArtError;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BYTES: u64 = 10 * 1024 * 1024;
const MAX_FILES: usize = 200;

/// Turns `mpris:artUrl` values into local files.
///
/// `file://` URLs resolve to their path. `http://` and `https://` URLs download to
/// `<dir>/art/<sha256 of the URL>.img` once. The cache keeps the newest 200 files by mtime.
#[derive(Debug, Clone)]
pub struct ArtCache {
    art_dir: PathBuf,
    agent: Agent,
    max_bytes: u64,
    max_files: usize,
}

impl ArtCache {
    /// Creates a cache that stores downloads under `dir/art`.
    pub fn new(dir: PathBuf) -> Self {
        Self::with_limits(dir, MAX_BYTES, MAX_FILES)
    }

    pub(crate) fn with_limits(dir: PathBuf, max_bytes: u64, max_files: usize) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(ring_provider()))
            .build();
        let agent = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .tls_config(tls)
            .build()
            .new_agent();
        Self {
            art_dir: dir.join("art"),
            agent,
            max_bytes,
            max_files,
        }
    }

    /// Returns a local file for an art URL.
    pub async fn resolve(&self, url: &str) -> Result<PathBuf, ArtError> {
        let (scheme, rest) = url
            .split_once(':')
            .filter(|(scheme, _)| is_scheme(scheme))
            .ok_or_else(|| ArtError::InvalidUrl(url.to_owned()))?;
        match scheme.to_ascii_lowercase().as_str() {
            "file" => file_path(url, rest),
            "http" | "https" => self.fetch(url).await,
            other => Err(ArtError::Unsupported(other.to_owned())),
        }
    }

    async fn fetch(&self, url: &str) -> Result<PathBuf, ArtError> {
        let target = self.art_dir.join(format!("{}.img", sha256_hex(url)));
        let agent = self.agent.clone();
        let url = url.to_owned();
        let dir = self.art_dir.clone();
        let (max_bytes, max_files) = (self.max_bytes, self.max_files);
        tokio::task::spawn_blocking(move || {
            if target.is_file() {
                touch(&target);
                return Ok(target);
            }
            download(&agent, &url, &dir, &target, max_bytes)?;
            prune(&dir, &target, max_files);
            Ok(target)
        })
        .await?
    }
}

/// The ring TLS provider. rustls deprecates it because it lacks post-quantum key exchange.
/// Album art is public data, and ring builds without the cmake step of aws-lc-sys.
#[expect(deprecated, reason = "ring lacks only post-quantum key exchange")]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// RFC 3986: `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`.
fn is_scheme(scheme: &str) -> bool {
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Decodes the path of a `file:` URL. Only an empty host or `localhost` is local.
fn file_path(url: &str, rest: &str) -> Result<PathBuf, ArtError> {
    let invalid = || ArtError::InvalidUrl(url.to_owned());
    let rest = rest.strip_prefix("//").ok_or_else(invalid)?;
    let (host, path) = rest.split_at(rest.find('/').ok_or_else(invalid)?);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return Err(invalid());
    }
    let end = path.find(['?', '#']).unwrap_or(path.len());
    let bytes: Vec<u8> = percent_decode_str(&path[..end]).collect();
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}

fn download(
    agent: &Agent,
    url: &str,
    dir: &Path,
    target: &Path,
    max_bytes: u64,
) -> Result<(), ArtError> {
    let mut response = agent.get(url).call().map_err(http_error)?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(max_bytes)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => ArtError::TooLarge(max_bytes),
            other => http_error(other),
        })?;
    fs::create_dir_all(dir)?;
    let partial = dir.join(format!(".{}.{}.part", std::process::id(), next_id()));
    let written = File::create(&partial)
        .and_then(|mut file| file.write_all(&bytes))
        .and_then(|()| fs::rename(&partial, target));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    Ok(written?)
}

fn http_error(error: ureq::Error) -> ArtError {
    match error {
        ureq::Error::Io(io) => ArtError::Io(io),
        other => ArtError::Http(Box::new(other)),
    }
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Marks a hit as new so that pruning keeps it.
fn touch(path: &Path) {
    let result = File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
    if let Err(error) = result {
        tracing::debug!(%error, path = %path.display(), "cannot update art mtime");
    }
}

/// Removes the oldest `.img` files until `max_files` remain. `keep` always stays.
fn prune(dir: &Path, keep: &Path, max_files: usize) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::debug!(%error, "cannot list the art cache");
            return;
        }
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "img"))
        .filter_map(|path| {
            let mtime = fs::metadata(&path).and_then(|m| m.modified()).ok()?;
            Some((mtime, path))
        })
        .collect();
    let excess = files.len().saturating_sub(max_files);
    files.sort();
    for (_, path) in files.iter().filter(|(_, path)| path != keep).take(excess) {
        if let Err(error) = fs::remove_file(path) {
            tracing::debug!(%error, path = %path.display(), "cannot remove old art");
        }
    }
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
mod tests;
