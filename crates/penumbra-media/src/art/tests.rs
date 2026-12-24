use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::thread;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use proptest::prelude::*;
use rstest::rstest;

use super::*;

/// A one-route HTTP server that counts requests.
struct Server {
    url: String,
    hits: Arc<AtomicUsize>,
}

fn serve(status: &'static str, body: Vec<u8>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/cover.jpg", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            counter.fetch_add(1, Ordering::SeqCst);
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                }
            }
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    Server { url, hits }
}

fn hits(server: &Server) -> usize {
    server.hits.load(Ordering::SeqCst)
}

#[test]
fn sha256_hex_matches_the_known_vector() {
    assert_eq!(
        sha256_hex("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[rstest]
#[case("file:///tmp/a%20b.png", "/tmp/a b.png")]
#[case("file://localhost/tmp/a.png", "/tmp/a.png")]
#[case("FILE:///tmp/x.jpg", "/tmp/x.jpg")]
#[case("file:///tmp/a.png?size=1#top", "/tmp/a.png")]
#[case("file:///tmp/%C3%A9t%C3%A9.png", "/tmp/été.png")]
fn file_urls_give_decoded_paths(#[case] url: &str, #[case] path: &str) {
    let rest = url.split_once(':').unwrap().1;
    assert_eq!(file_path(url, rest).unwrap(), PathBuf::from(path));
}

#[test]
fn file_url_keeps_invalid_utf8() {
    let url = "file:///tmp/%FF.png";
    let path = file_path(url, &url[5..]).unwrap();
    assert_eq!(path.as_os_str().as_encoded_bytes(), b"/tmp/\xFF.png");
}

#[rstest]
#[case("file://server/share/a.png")]
#[case("file:/tmp/a.png")]
#[case("/tmp/a.png")]
#[case("")]
#[tokio::test]
async fn bad_urls_are_invalid(#[case] url: &str) {
    let dir = tempfile::tempdir().unwrap();
    let cache = ArtCache::new(dir.path().to_owned());
    assert!(matches!(
        cache.resolve(url).await,
        Err(ArtError::InvalidUrl(u)) if u == url
    ));
}

#[rstest]
#[case("data:image/png;base64,AAAA", "data")]
#[case("ftp://example.org/a.png", "ftp")]
#[tokio::test]
async fn other_schemes_are_unsupported(#[case] url: &str, #[case] scheme: &str) {
    let dir = tempfile::tempdir().unwrap();
    let cache = ArtCache::new(dir.path().to_owned());
    assert!(matches!(
        cache.resolve(url).await,
        Err(ArtError::Unsupported(s)) if s == scheme
    ));
}

#[tokio::test]
async fn file_urls_are_not_copied() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("my cover.png");
    fs::write(&source, b"png").unwrap();
    let url = format!("file://{}", dir.path().join("my%20cover.png").display());
    let cache = ArtCache::new(dir.path().join("cache"));
    assert_eq!(cache.resolve(&url).await.unwrap(), source);
    assert!(!dir.path().join("cache").exists());
}

#[tokio::test]
async fn http_downloads_once_and_reuses_the_file() {
    let server = serve("200 OK", b"jpeg bytes".to_vec());
    let dir = tempfile::tempdir().unwrap();
    let cache = ArtCache::new(dir.path().to_owned());

    let first = cache.resolve(&server.url).await.unwrap();
    let expected = dir
        .path()
        .join("art")
        .join(format!("{}.img", sha256_hex(&server.url)));
    assert_eq!(first, expected);
    assert_eq!(fs::read(&first).unwrap(), b"jpeg bytes");
    assert_eq!(hits(&server), 1);

    let second = cache.resolve(&server.url).await.unwrap();
    assert_eq!(second, first);
    assert_eq!(hits(&server), 1);
}

#[tokio::test]
async fn http_errors_store_nothing() {
    let server = serve("404 Not Found", b"missing".to_vec());
    let dir = tempfile::tempdir().unwrap();
    let cache = ArtCache::new(dir.path().to_owned());
    assert!(matches!(
        cache.resolve(&server.url).await,
        Err(ArtError::Http(_))
    ));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn downloads_over_the_cap_fail() {
    let server = serve("200 OK", vec![7u8; 65]);
    let dir = tempfile::tempdir().unwrap();
    let cache = ArtCache::with_limits(dir.path().to_owned(), 64, MAX_FILES);
    assert!(matches!(
        cache.resolve(&server.url).await,
        Err(ArtError::TooLarge(64))
    ));
    assert!(!dir.path().join("art").exists());

    let server = serve("200 OK", vec![7u8; 64]);
    let path = cache.resolve(&server.url).await.unwrap();
    assert_eq!(fs::metadata(path).unwrap().len(), 64);
}

#[test]
fn default_limits_follow_the_issue() {
    assert_eq!(MAX_BYTES, 10 * 1024 * 1024);
    assert_eq!(MAX_FILES, 200);
    assert_eq!(TIMEOUT, Duration::from_secs(5));
}

fn aged_file(dir: &Path, name: &str, age_secs: u64) -> PathBuf {
    let path = dir.join(name);
    let file = File::create(&path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
        .unwrap();
    path
}

#[tokio::test]
async fn the_cache_removes_the_oldest_files() {
    let server = serve("200 OK", b"new".to_vec());
    let dir = tempfile::tempdir().unwrap();
    let art = dir.path().join("art");
    fs::create_dir_all(&art).unwrap();
    let oldest = aged_file(&art, "a.img", 300);
    let older = aged_file(&art, "b.img", 200);
    let newer = aged_file(&art, "c.img", 100);
    let other = aged_file(&art, "notes.txt", 400);

    let cache = ArtCache::with_limits(dir.path().to_owned(), MAX_BYTES, 2);
    let fresh = cache.resolve(&server.url).await.unwrap();

    assert!(!oldest.exists());
    assert!(!older.exists());
    assert!(newer.exists());
    assert!(fresh.exists());
    assert!(other.exists());
}

#[tokio::test]
async fn a_hit_counts_as_new() {
    let dir = tempfile::tempdir().unwrap();
    let art = dir.path().join("art");
    fs::create_dir_all(&art).unwrap();
    let url = "https://example.invalid/cover.jpg";
    let hit = aged_file(&art, &format!("{}.img", sha256_hex(url)), 500);
    let before = fs::metadata(&hit).unwrap().modified().unwrap();

    let cache = ArtCache::new(dir.path().to_owned());
    assert_eq!(cache.resolve(url).await.unwrap(), hit);
    assert!(fs::metadata(&hit).unwrap().modified().unwrap() > before);
}

proptest! {
    #[test]
    fn encoded_paths_decode_back(parts in prop::collection::vec("[^/\u{0}]{1,12}", 1..5)) {
        let path = format!("/{}", parts.join("/"));
        let encoded: Vec<String> = parts
            .iter()
            .map(|part| utf8_percent_encode(part, NON_ALPHANUMERIC).to_string())
            .collect();
        let url = format!("file:///{}", encoded.join("/"));
        prop_assert_eq!(file_path(&url, &url[5..]).unwrap(), PathBuf::from(path));
    }
}
