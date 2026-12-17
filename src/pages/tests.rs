use super::*;
use crate::{
    data::{NoEdits, install},
    edits::Settings,
};
use axum::body::{Body, to_bytes};
use tower::ServiceExt;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/catalogue-2026-11-05");
const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/page-tests");

fn snapshot() -> Snapshot {
    let books = books::Books::open(std::path::Path::new(FIXTURE)).expect("fixture");
    Snapshot::new(Arc::new(books), None, Arc::new(NoEdits))
}

async fn get(address: &str) -> (u16, String, String) {
    install(snapshot());
    let settings =
        Settings { directory: format!("{SCRATCH}/edits").into(), export: None };
    let edits = Edits::open(settings).expect("edits");
    let request = axum::http::Request::get(address).body(Body::empty()).unwrap();
    let response = router(edits).oneshot(request).await.expect("answer");
    let location = response.headers().get(header::LOCATION);
    let location = location.and_then(|value| value.to_str().ok()).unwrap_or_default();
    let location = location.to_string();
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX).await.expect("body");
    (status, location, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn pages_have_one_address() {
    for (address, status, target) in [
        ("/b/010/en", 301, "/b/10/en"),
        ("/b/10/en/", 301, "/b/10/en"),
        ("/b/10/en?utm_source=x", 301, "/b/10/en"),
        ("/b/10", 301, "/b/10/en"),
        ("/b/10/fi", 301, "/b/10/en"),
        ("/b/5", 301, "/b/10/en"),
        ("/b/9/en", 301, "/b/12/en"),
        ("/b/13/de", 301, "/b/13/en"),
        ("/a/100", 301, "/a/100/en"),
        ("/a/103/de", 301, "/a/100/de"),
        ("/a/101/de", 301, "/a/101/en"),
        ("/a/100/en?p=9", 301, "/a/100/en"),
        ("/series/10", 301, "/series/10/en"),
        ("/l/en?p=0", 301, "/l/en"),
        ("/s?q=dune&x=1", 301, "/s?q=dune"),
        ("/s?q=0-7475-3269-9", 303, "/b/10/en"),
        ("/s", 303, "/"),
        ("/isbn/9780747532699", 303, "/b/10/en"),
        ("/books", 308, "/"),
        ("/books/sitemap/en-0.xml", 308, "/sitemap/en-0.xml"),
    ] {
        let (found, location, _) = get(address).await;
        assert_eq!((found, location.as_str()), (status, target), "{address}");
        if status == 301 && target != "/s?q=dune" {
            assert_eq!(get(target).await.0, 200, "{address} takes one hop");
        }
    }
}

#[tokio::test]
async fn pages_show_the_catalogue() {
    for (address, text) in [
        ("/b/10/en", "Harry Potter and the Philosopher&#39;s Stone"),
        ("/a/100/en", "J. K. Rowling"),
        ("/series/10/en", "Books in reading order"),
        ("/l/en", "most read first"),
        ("/s?q=harry+potter", "Harry Potter"),
        ("/", "The free book app for Android"),
    ] {
        let (status, _, page) = get(address).await;
        assert_eq!(status, 200, "{address}");
        assert!(page.contains(text), "{address}");
        assert!(page.contains("<main"), "{address}");
    }
}

#[tokio::test]
async fn missing_pages_are_not_on_the_shelf() {
    for address in
        ["/b/999", "/b/x", "/b/10/en/x/y", "/a/999", "/a/100/xx", "/l/xx", "/x"]
    {
        let (status, _, page) = get(address).await;
        assert_eq!(status, 404, "{address}");
        assert!(page.contains("This book is not on the shelf"), "{address}");
    }
}

#[test]
fn sitemaps_list_books_authors_and_series() {
    let directory = std::path::Path::new(SCRATCH).join("sitemaps");
    sitemap::write(&snapshot(), &directory).expect("sitemaps");
    let index = std::fs::read_to_string(directory.join("sitemap.xml")).unwrap();
    assert!(index.contains("<loc>https://shlf.bid/sitemap/en-0.xml</loc>"));
    let english = std::fs::read_to_string(directory.join("sitemap/en-0.xml")).unwrap();
    for entry in [
        "<loc>https://shlf.bid/l/en</loc>",
        "<loc>https://shlf.bid/b/10/en</loc><image:image>",
        "<loc>https://shlf.bid/a/100/en</loc>",
        "<loc>https://shlf.bid/series/10/en</loc>",
    ] {
        assert!(english.contains(entry), "{entry}");
    }
}
