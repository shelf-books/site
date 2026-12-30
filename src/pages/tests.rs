// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{data::install, edits::Settings, tests::snapshot};
use axum::body::{Body, to_bytes};
use tower::ServiceExt;

const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/page-tests");

async fn get(address: &str) -> (u16, String, String) {
    get_in("", address).await
}

async fn get_in(languages: &str, address: &str) -> (u16, String, String) {
    install(snapshot());
    let settings =
        Settings { directory: format!("{SCRATCH}/edits").into(), export: None };
    let edits = Edits::open(settings).expect("edits");
    let request = axum::http::Request::get(address)
        .header(header::ACCEPT_LANGUAGE, languages)
        .body(Body::empty())
        .unwrap();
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
        ("/tag/fantasy", 301, "/tag/fantasy/en"),
        ("/tag/fantasy/en?x=1", 301, "/tag/fantasy/en"),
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
        ("/language/en", "<a href=/tag/fantasy/en>"),
        ("/tag/fantasy/en", "popular English books"),
        ("/books/recent/en", "<h1>Recent books</h1>"),
        ("/books/series/en", "/book/10/en"),
        ("/books/rated/de", "<h1>Am besten bewertet</h1>"),
        ("/book/10/en", "<a href=/tag/fantasy/en>"),
        ("/search?q=harry+potter", "Harry Potter"),
        ("/", "Find any book"),
        ("/", "<a href=/tag/fantasy/en><b>Fantasy</b>"),
        ("/app", "The free book app for Android"),
        ("/app", "https://shlf.bid/fdroid/repo?fingerprint="),
    ] {
        let (status, _, page) = get(address).await;
        assert_eq!(status, 200, "{address}");
        assert!(page.contains(text), "{address}");
        assert!(page.contains("<main"), "{address}");
    }
}

#[tokio::test]
async fn pages_speak_the_language_of_their_address() {
    for (address, texts) in [
        ("/book/13/en", ["<html lang=en dir=ltr ", "Edit this book", "Search"]),
        ("/author/100/de", ["<html lang=de dir=ltr ", "Autor bearbeiten", "Suchen"]),
        ("/language/de", ["<html lang=de dir=ltr ", "meistgelesene zuerst", "Katalog"]),
    ] {
        let (_, _, page) = get(address).await;
        for text in texts {
            assert!(page.contains(text), "{address} {text}");
        }
        assert!(!page.contains("data-languages"), "{address} stays in its language");
    }
    assert!(get("/").await.2.contains("data-languages"));
}

#[tokio::test]
async fn other_pages_get_texts_by_their_english() {
    let (status, _, texts) = get("/texts/1/de").await;
    let texts: Value = serde_json::from_str(&texts).unwrap();
    assert_eq!((status, &texts["Search"]), (200, &json!("Suchen")));
    assert_eq!(get("/texts/1/xx").await.0, 404);
}

#[tokio::test]
async fn catalogue_pages_link_the_app_without_its_download() {
    for address in ["/book/10/en", "/language/en"] {
        let (_, _, page) = get(address).await;
        assert!(page.contains("https://app.shlf.bid/"), "{address}");
        assert!(!page.contains("shelf.apk"), "{address}");
    }
    for address in ["/", "/app"] {
        assert!(get(address).await.2.contains("shelf.apk"), "{address}");
    }
    for address in ["/", "/api", "/book/10/en"] {
        assert!(get(address).await.2.contains("<a class=to-app "), "{address}");
    }
}

#[tokio::test]
async fn counts_are_those_of_the_catalogue() {
    let books = snapshot().books.group_count();
    let (_, _, texts) = get("/texts/1/de").await;
    for (address, text) in [
        ("/", format!("catalogue of {books} books")),
        ("/", "<a href=/language/de lang=de title=\"German\"><b>Deutsch</b>".into()),
        ("/api", format!("Search {books} books and ")),
        ("/llms.txt", format!("{books} books and ")),
        ("/.well-known/mcp.json", format!("{books} books")),
    ] {
        let (_, _, page) = get(address).await;
        assert!(page.contains(&text), "{address} {text}");
        assert!(!page.contains("%b") && !page.contains("%a "), "{address}");
    }
    assert!(texts.contains(&format!("{books} Büchern")));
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
        "/tag/xx",
        "/tag/xx/en",
        "/tag/fantasy/xx",
        "/books/rated/xx",
        "/books/x/en",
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
        "<loc>https://shlf.bid/tag/fantasy/en</loc>",
        "<loc>https://shlf.bid/book/10/en</loc><image:image>",
        "<loc>https://shlf.bid/author/100/en</loc>",
        "<loc>https://shlf.bid/series/10/en</loc>",
    ] {
        assert!(english.contains(entry), "{entry}");
    }
}

#[tokio::test]
async fn random_books_are_in_the_language_of_the_visitor() {
    for (languages, code) in [
        ("de-DE,de;q=0.9,en;q=0.8", "/de"),
        ("xx,sv;q=0.5", "/sv"),
        ("xx", "/en"),
        ("", "/en"),
    ] {
        for _ in 0..10 {
            let (status, location, _) = get_in(languages, "/random").await;
            assert_eq!(status, 303);
            assert!(location.ends_with(code), "{languages}: {location}");
        }
    }
}

#[tokio::test]
async fn subjects_a_language_lacks_move_to_english() {
    let (status, location, _) = get("/tag/science-fiction/de").await;
    assert_eq!((status, location.as_str()), (301, "/tag/science-fiction/en"));
}

#[tokio::test]
async fn a_page_says_how_many_of_the_known_editions_it_lists() {
    let (_, _, page) = get("/book/10/en").await;
    assert!(page.contains("34 editions, 1 listed"));
}

#[tokio::test]
async fn endpoints_link_to_operations_of_the_reference() {
    let (_, _, page) = get("/api").await;
    let links = page.split("href=/docs#/").skip(1);
    let links: Vec<_> = links.map(|rest| rest.split('>').next().unwrap()).collect();
    assert!(!links.is_empty());
    for link in links {
        let (tag, operation) = link.split_once('/').unwrap();
        let spec: Value = serde_json::from_str(crate::api::OPENAPI).unwrap();
        let paths = spec["paths"].as_object().unwrap();
        let is_known = paths.values().any(|path| {
            path["get"]["operationId"] == operation && path["get"]["tags"][0] == tag
        });
        assert!(is_known, "{link}");
    }
}

#[tokio::test]
async fn the_guide_lists_the_fields_of_every_operation() {
    let (_, _, page) = get("/api").await;
    let spec: Value = serde_json::from_str(crate::api::OPENAPI).unwrap();
    for address in spec["paths"].as_object().unwrap().keys() {
        assert!(page.contains(&format!("<summary><code>{address}</code>")), "{address}");
    }
    for field in ["year_from", "authors.name", "stats.readers", "series.position"] {
        assert!(page.contains(&format!("<code>{field}</code>")), "{field}");
    }
}

#[tokio::test]
async fn pages_are_markdown_for_those_who_ask() {
    install(snapshot());
    let settings =
        Settings { directory: format!("{SCRATCH}/edits").into(), export: None };
    let pages = router(Edits::open(settings).expect("edits"));
    for (address, accepted, kind) in [
        ("/", "text/markdown, text/html;q=0.9", "text/markdown"),
        ("/app", "text/markdown", "text/markdown"),
        ("/book/10/en", "text/html;q=0.5, text/markdown", "text/markdown"),
        ("/x", "text/markdown", "text/markdown"),
        ("/index.md", "*/*", "text/markdown"),
        ("/search.md?q=dune", "*/*", "text/markdown"),
        ("/api", "text/html, text/markdown;q=0.5", "text/html"),
        ("/api", "*/*", "text/html"),
        ("/robots.txt", "text/markdown", "text/plain"),
    ] {
        let request = Request::get(address).header(header::ACCEPT, accepted);
        let request = request.body(Body::empty()).unwrap();
        let response = pages.clone().oneshot(request).await.unwrap();
        let found = response.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(found.starts_with(kind), "{address} {accepted}: {found}");
    }
}

#[tokio::test]
async fn markdown_addresses_move_to_markdown() {
    for (address, target) in [
        ("/book/10.md", "/book/10/en.md"),
        ("/search.md?q=dune&x=1", "/search.md?q=dune"),
        ("/books.md", "/index.md"),
    ] {
        assert_eq!(get(address).await.1, target, "{address}");
    }
}

#[tokio::test]
async fn markdown_keeps_what_the_pages_say() {
    for (address, text) in [
        ("/index.md", "# Find any book"),
        ("/app.md", "# The free book app for Android"),
        ("/book/10/en.md", "by [J. K. Rowling](https://shlf.bid/author/100/en)"),
        ("/api.md", "| `year_from` | *integer* |"),
        ("/docs.md", "# Free Book API"),
    ] {
        let (status, _, page) = get(address).await;
        assert_eq!(status, 200, "{address}");
        assert!(page.contains(text), "{address} {text}");
        assert!(!page.contains("<a ") && !page.contains("&#10;"), "{address}");
    }
}

#[test]
fn a_surname_links_to_its_most_read_author() {
    let snapshot = snapshot();
    let link = |name: &str| author::author_link(&snapshot, name);
    assert!(link("Frank Herbert").is_some());
    assert_eq!(link("Herbert"), link("Frank Herbert"));
    assert_eq!(link("Herbart"), None);
}
