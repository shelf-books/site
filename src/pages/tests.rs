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
        ("/b/010/en", 301, "/book/10/en"),
        ("/b/10/en/", 301, "/book/10/en"),
        ("/b/10/en?utm_source=x", 301, "/book/10/en"),
        ("/b/10", 301, "/book/10/en"),
        ("/b/10/fi", 301, "/book/10/en"),
        ("/b/5", 301, "/book/10/en"),
        ("/b/9/en", 301, "/book/12/en"),
        ("/b/13/de", 301, "/book/13/en"),
        ("/book/10", 301, "/book/10/en"),
        ("/book/5/en", 301, "/book/10/en"),
        ("/a/100", 301, "/author/100/en"),
        ("/a/103/de", 301, "/author/100/de"),
        ("/a/101/de", 301, "/author/101/en"),
        ("/a/100/en?x=1", 301, "/author/100/en"),
        ("/author/100", 301, "/author/100/en"),
        ("/series/10", 301, "/series/10/en"),
        ("/l/en", 301, "/language/en"),
        ("/l/en?p=0", 301, "/language/en"),
        ("/s?q=dune&x=1", 301, "/search?q=dune"),
        ("/s?q=harry+potter&p=1", 301, "/search?q=harry+potter&p=1"),
        ("/search?q=0-7475-3269-9", 303, "/book/10/en"),
        ("/search", 303, "/"),
        ("/isbn/9780747532699", 303, "/book/10/en"),
        ("/books", 308, "/"),
        ("/books/sitemap/en-0.xml", 308, "/sitemap/en-0.xml"),
    ] {
        let (found, location, _) = get(address).await;
        assert_eq!((found, location.as_str()), (status, target), "{address}");
        if status == 301 {
            assert_eq!(get(target).await.0, 200, "{address} takes one hop");
        }
    }
}

#[tokio::test]
async fn old_cover_and_asset_addresses_move() {
    let (status, location, _) = get("/b/10/en/160.avif").await;
    assert_eq!((status, location.as_str()), (301, "/book/10/en/160.avif"));
    let (status, location, _) = get("/s/style.69d63946bfb6.css").await;
    assert_eq!((status, location.as_str()), (301, assets::STYLE_CSS));
    assert_eq!(get(assets::STYLE_CSS).await.0, 200);
}

#[tokio::test]
async fn pages_show_the_catalogue() {
    for (address, text) in [
        ("/book/10/en", "Harry Potter and the Philosopher&#39;s Stone"),
        ("/author/100/en", "J. K. Rowling"),
        ("/series/10/en", "Books in reading order"),
        ("/language/en", "most read first"),
        ("/search?q=harry+potter", "Harry Potter"),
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
    for address in [
        "/book/999",
        "/book/x",
        "/book/10/en/x/y",
        "/author/999",
        "/author/100/xx",
        "/language/xx",
        "/x",
    ] {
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
        "<loc>https://shlf.bid/language/en</loc>",
        "<loc>https://shlf.bid/book/10/en</loc><image:image>",
        "<loc>https://shlf.bid/author/100/en</loc>",
        "<loc>https://shlf.bid/series/10/en</loc>",
    ] {
        assert!(english.contains(entry), "{entry}");
    }
}
