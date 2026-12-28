// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

mod assets;
mod author;
mod book;
mod drawings;
mod home;
mod lists;
mod markdown;
mod reference;
#[cfg(test)]
mod tests;

use crate::{
    api::{CACHE_TAG, versioned},
    covers::Covers,
    data::{self, Snapshot},
    edits::Edits,
    purge::{self, CATALOGUE},
    sitemap,
    texts::{self, Texts},
};
use askama::Template;
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{env, sync::Arc};

const PAGE_CACHE: &str = "public, max-age=3600, s-maxage=604800, \
    stale-while-revalidate=604800, stale-if-error=2592000";
const ROBOTS: &str = include_str!("../templates/robots.txt");
const LLMS: &str = include_str!("../templates/agents/llms.txt");
const SKILL: &str = include_str!("../templates/agents/SKILL.md");
const SERVER_CARD: &str = include_str!("../templates/agents/server-card.json");
const API_CATALOG: &str = include_str!("../templates/agents/api-catalog.json");
const SECURITY: &str = include_str!("../templates/agents/security.txt");
const TEXT: &str = "text/plain; charset=utf-8";
const JSON: &str = "application/json";
const PER_PAGE: usize = 50;
const MAX_PAGE: usize = 50;
const MIN_RATINGS: u32 = 5;
pub const SITE: &str = "https://shlf.bid";

type Loaded = Extension<Arc<Snapshot>>;

pub struct Site {
    covers: Arc<Covers>,
    edits: Arc<Edits>,
}

macro_rules! fixed_pages {
    ($($name:ident = $path:literal),* $(,)?) => {
        $(
            #[derive(Default, Template)]
            #[template(path = $path)]
            struct $name {
                texts: Texts,
            }
        )*
    };
}

fixed_pages! {
    Api = "api.html",
    App = "app.html",
    LostBooks = "lost-books.html",
    Edit = "edit.html",
    Review = "review.html",
    Translate = "translate.html",
    Privacy = "privacy.html",
    Terms = "terms.html",
    Missing = "404.html",
}

#[derive(Template)]
#[template(path = "docs.html")]
struct Docs;

pub fn router(edits: Arc<Edits>) -> Router {
    let covers = env::var("COVERS_DIR").unwrap_or_else(|_| "covers".into());
    let covers = Arc::new(Covers::new(covers.into()));
    tokio::spawn(book::prepare_covers(covers.clone()));
    tokio::spawn(covers.clone().keep_space());
    let site = Arc::new(Site { covers, edits });
    let catalogue = Router::new()
        .route("/search", get(lists::search))
        .route("/book/{*path}", get(book::book_or_cover))
        .route("/author/{*path}", get(author::author_or_photo))
        .route("/series/{*path}", get(lists::series))
        .route("/new/{id}", get(lists::new_book))
        .route("/language/{code}", get(lists::language))
        .route("/tag/{slug}", get(lists::tag_in_english))
        .route("/tag/{slug}/{code}", get(lists::tagged_books))
        .route("/books/{list}/{code}", get(lists::chosen_books))
        .route("/isbn/{isbn}", get(lists::isbn))
        .route("/random", get(lists::random))
        .layer(middleware::from_fn(prepare));
    let pages = Router::new()
        .merge(catalogue)
        .route("/", get(home::home))
        .route("/app", get(|| fixed(App::default())))
        .route("/api", get(|| fixed(Api::default())))
        .route("/docs", get(|| fixed(Docs)))
        .route("/privacy", get(|| fixed(Privacy::default())))
        .route("/terms", get(|| fixed(Terms::default())))
        .route("/lost-books", get(|| fixed(LostBooks::default())))
        .route("/edit", get(|| fixed(Edit::default())))
        .route("/review", get(|| fixed(Review::default())))
        .route("/translate", get(|| fixed(Translate::default())))
        .route("/robots.txt", get(|| async { file(ROBOTS, TEXT) }))
        .route("/llms.txt", get(|| async { sized_file(LLMS, TEXT) }))
        .route("/.well-known/security.txt", get(|| async { file(SECURITY, TEXT) }))
        .route("/.well-known/mcp.json", get(|| async { sized_file(SERVER_CARD, JSON) }))
        .route(
            "/.well-known/mcp/server-card.json",
            get(|| async { sized_file(SERVER_CARD, JSON) }),
        )
        .route(
            "/.well-known/api-catalog",
            get(|| async { file(API_CATALOG, "application/linkset+json") }),
        )
        .route("/.well-known/agent-skills/index.json", get(skills))
        .route(
            "/.well-known/agent-skills/book-lookup/SKILL.md",
            get(|| async { file(SKILL, "text/markdown; charset=utf-8") }),
        )
        .route("/assets/{file}", get(assets::asset))
        .route("/texts/{version}/{code}", get(translated_texts))
        .route("/sitemap.xml", get(sitemap::index))
        .route("/sitemap/{file}", get(sitemap::file))
        .route("/books", get(|| async { Redirect::permanent("/") }))
        .route(
            "/books/sitemap.xml",
            get(|| async { Redirect::permanent("/sitemap.xml") }),
        )
        .route("/books/sitemap/{file}", get(old_sitemap))
        .fallback(|| async { not_found() })
        .layer(middleware::from_fn(one_address))
        .layer(Extension(site));
    Router::new().fallback(move |request| markdown::serve(pages, request))
}

async fn prepare(mut request: Request, next: Next) -> Response {
    let Some(snapshot) = data::current() else {
        let message = "The catalogue is loading, try again in a minute.";
        return (StatusCode::SERVICE_UNAVAILABLE, message).into_response();
    };
    let known = request.headers().get(header::IF_NONE_MATCH).cloned();
    request.extensions_mut().insert(snapshot);
    let mut response = next.run(request).await;
    let status = response.status();
    let headers = response.headers_mut();
    let tags = headers.get(CACHE_TAG).and_then(|tags| tags.to_str().ok());
    let tags = tags.map_or(CATALOGUE.to_string(), |tags| format!("{CATALOGUE},{tags}"));
    headers.insert(CACHE_TAG, HeaderValue::from_str(&tags).expect("tags are a header"));
    if headers.contains_key(header::CACHE_CONTROL) || status.is_client_error() {
        return response;
    }
    let response = cached(response);
    if status == StatusCode::OK { versioned(known, response).await } else { response }
}

async fn one_address(request: Request, next: Next) -> Response {
    let uri = request.uri();
    let wanted = address(uri.path(), uri.query().unwrap_or_default());
    if uri.path_and_query().is_some_and(|given| given.as_str() == wanted) {
        return next.run(request).await;
    }
    let snapshot = data::current();
    let canonical = snapshot.and_then(|snapshot| canonical(&snapshot, &wanted));
    cached(moved(canonical.unwrap_or(wanted)))
}

fn canonical(snapshot: &Snapshot, wanted: &str) -> Option<String> {
    let (path, query) = wanted
        .split_once('?')
        .map_or((wanted, None), |(path, query)| (path, Some(query)));
    let (kind, rest) = path.strip_prefix('/')?.split_once('/')?;
    let (id, code) = number_and_code(rest)?;
    let found = match kind {
        "book" => book::canonical(snapshot, id, code),
        "author" => author::canonical(snapshot, id, code),
        "series" => lists::series_link(snapshot, id, code),
        _ => None,
    }?;
    Some(query.map_or_else(|| found.clone(), |query| format!("{found}?{query}")))
}

async fn fixed(page: impl Template) -> Response {
    cached(render(page))
}

fn render(page: impl Template) -> Response {
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(error) => panic!("template does not render: {error}"),
    }
}

fn sized_file(content: &str, kind: &'static str) -> Response {
    file(Texts::default().sized(content), kind)
}

fn file(content: impl IntoResponse, kind: &'static str) -> Response {
    cached(([(header::CONTENT_TYPE, kind)], content).into_response())
}

pub fn texts_address() -> String {
    let data = data::current();
    let release = data.as_ref().map_or("", |data| &data.books.release);
    format!("/texts/{}/", purge::served(release))
}

/// The version in the address changes with the pages, so browsers may keep the texts.
async fn translated_texts(Path((_, code)): Path<(String, String)>) -> Response {
    let Some(mut found) = texts::by_english(&code) else { return not_found() };
    if let Some(snapshot) = data::current() {
        add_subjects(&snapshot, &code, &mut found);
    }
    ([(header::CACHE_CONTROL, assets::CACHE)], Json(found)).into_response()
}

fn add_subjects(snapshot: &Snapshot, code: &str, texts: &mut Map<String, Value>) {
    let books = &snapshot.books;
    let Some(language) = books.language(code) else { return };
    let Some(english) = books.language("en") else { return };
    for tag in &books.languages[usize::from(english)].tags {
        if let Some(own) = snapshot.tag_of(language, &tag.slug) {
            texts.entry(&tag.label).or_insert_with(|| json!(own.label));
        }
    }
}

async fn skills() -> Response {
    let digest = format!("sha256:{}", crate::edits::hex(&Sha256::digest(SKILL)));
    let skill = json!({
        "name": "book-lookup",
        "type": "skill-md",
        "description": SKILL.lines().find_map(|line| line.strip_prefix("description: ")),
        "url": "/.well-known/agent-skills/book-lookup/SKILL.md",
        "digest": digest,
    });
    let schema = "https://schemas.agentskills.io/discovery/0.2.0/schema.json";
    cached(Json(json!({ "$schema": schema, "skills": [skill] })).into_response())
}

fn cached(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(PAGE_CACHE));
    headers.entry(CACHE_TAG).or_insert(HeaderValue::from_static(CATALOGUE));
    response
}

pub fn not_found() -> Response {
    (StatusCode::NOT_FOUND, render(Missing::default())).into_response()
}

async fn old_sitemap(Path(file): Path<String>) -> Redirect {
    Redirect::permanent(&format!("/sitemap/{file}"))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Parameters {
    q: String,
    p: usize,
}

struct Row {
    link: String,
    title: String,
    subtitle: String,
    author: String,
    /// What it has in common with the book of the page.
    shared: String,
    detail: String,
    rating: String,
    cover: String,
}

struct Item {
    text: String,
    link: String,
}

struct Detail {
    label: &'static str,
    items: Vec<Item>,
}

struct Pager {
    shown: std::ops::Range<usize>,
    link: String,
    previous: Option<String>,
    next: Option<String>,
}

impl Pager {
    fn new(base: &str, page: usize, total: usize) -> Option<Pager> {
        let start = page * PER_PAGE;
        let end = total.min(start + PER_PAGE);
        (page == 0 || start < total).then(|| Pager {
            shown: start..end,
            link: page_link(base, page),
            previous: page.checked_sub(1).map(|page| page_link(base, page)),
            next: (end < total).then(|| page_link(base, page + 1)),
        })
    }
}

fn page_link(base: &str, page: usize) -> String {
    let separator = if base.contains('?') { '&' } else { '?' };
    if page == 0 { base.to_string() } else { format!("{base}{separator}p={page}") }
}

fn row(snapshot: &Snapshot, number: u32, texts: Texts) -> Row {
    let (edition, card) = snapshot.card(number);
    let authors = snapshot.authors(edition, &card);
    let names = authors.iter().take(2).map(|(_, name)| *name).collect::<Vec<_>>();
    let year = year(snapshot.year(edition));
    let language = texts.language(snapshot.code(edition));
    let series = snapshot.series_of(edition);
    let series = series.map(|series| format!("{} #{}", series.name, series.position));
    let rating = (edition.ratings >= MIN_RATINGS).then(|| edition.rating());
    Row {
        link: book_link(snapshot.id(edition), snapshot.code(edition)),
        title: card.title.to_string(),
        subtitle: card.subtitle.to_string(),
        author: names.first().copied().unwrap_or_default().to_string(),
        shared: String::new(),
        detail: joined(&[
            &names.join(", "),
            &year,
            language,
            &series.unwrap_or_default(),
        ]),
        rating: rating.map(|rating| format!("★ {rating:.1}")).unwrap_or_default(),
        cover: sized(snapshot.cover_path(edition), 160),
    }
}

fn book_link(id: u32, code: &str) -> String {
    format!("/book/{id}/{code}")
}

fn tag_link(slug: &str, code: &str) -> String {
    format!("/tag/{slug}/{code}")
}

fn sized(path: Option<String>, width: u32) -> String {
    path.map(|path| format!("{path}/{width}.avif")).unwrap_or_default()
}

fn year(year: impl Into<i64>) -> String {
    match year.into() {
        0 => String::new(),
        year => year.to_string(),
    }
}

/// Without links, each text once.
fn plain(texts: Vec<String>) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    for text in texts.into_iter().filter(|text| !text.is_empty()) {
        if !found.iter().any(|known| known.text == text) {
            found.push(Item { text, link: String::new() });
        }
    }
    found
}

fn joined(texts: &[&str]) -> String {
    let texts = texts.iter().copied().filter(|text| !text.is_empty());
    texts.collect::<Vec<_>>().join(" · ")
}

fn linked_data(value: Value) -> String {
    let is_filled = |value: &Value| match value {
        Value::Null => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        _ => true,
    };
    let Value::Object(fields) = value else { return String::new() };
    let mut fields: Map<String, Value> =
        fields.into_iter().filter(|(_, value)| is_filled(value)).collect();
    fields.insert("@context".into(), json!("https://schema.org"));
    Value::Object(fields).to_string().replace('<', "\\u003c")
}

fn number_and_code(path: &str) -> Option<(u32, Option<&str>)> {
    let (number, code) = match path.split_once('/') {
        Some((number, code)) if !code.contains('/') => (number, Some(code)),
        Some(_) => return None,
        None => (path, None),
    };
    Some((number.parse().ok()?, code))
}

fn tagged(mut response: Response, tag: String) -> Response {
    let tag = HeaderValue::from_str(&tag).expect("tags are a header");
    response.headers_mut().insert(CACHE_TAG, tag);
    response
}

fn moved(target: String) -> Response {
    (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, target)]).into_response()
}

fn address(path: &str, query: &str) -> String {
    let is_isbn = path.starts_with("/isbn/");
    let path = match path.trim_end_matches('/') {
        "" => "/",
        path => path,
    };
    let segments = path.split('/').map(|segment| {
        let is_number =
            !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit());
        match segment.trim_start_matches('0') {
            "" if is_number => "0",
            number if is_number && !is_isbn => number,
            _ => segment,
        }
    });
    let path = renamed(&segments.collect::<Vec<_>>().join("/"));
    let known: &[&str] = match path.as_str() {
        "/search" => &["q", "p"],
        "/random" => &[],
        _ if path.starts_with("/book/") || path.starts_with("/isbn/") => &[],
        _ => &["p"],
    };
    let parameters = query.split('&').filter(|parameter| {
        let name = parameter.split('=').next().unwrap_or_default();
        known.contains(&name) && *parameter != "p=0"
    });
    let query = parameters.collect::<Vec<_>>().join("&");
    if query.is_empty() { path } else { format!("{path}?{query}") }
}

fn renamed(path: &str) -> String {
    let (first, rest) = path[1..].split_once('/').unwrap_or((&path[1..], ""));
    let first = match (first, rest) {
        ("s", "") => "search",
        ("s", _) => return assets::current(rest),
        ("b", _) => "book",
        ("a", _) => "author",
        ("l", _) => "language",
        ("n", _) => "new",
        _ => return path.to_string(),
    };
    if rest.is_empty() { format!("/{first}") } else { format!("/{first}/{rest}") }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn lists_are_cut_into_linked_pages() {
        let first = Pager::new("/l/en", 0, 120).unwrap();
        assert_eq!((first.shown, first.link.as_str()), (0..50, "/l/en"));
        assert_eq!((first.previous, first.next.as_deref()), (None, Some("/l/en?p=1")));
        let last = Pager::new("/l/en", 2, 120).unwrap();
        assert_eq!((last.shown, last.next), (100..120, None));
        assert!(Pager::new("/l/en", 3, 120).is_none());
    }

    #[test]
    fn pages_have_one_address() {
        for (path, query, wanted) in [
            ("/b/010/en/", "", "/book/10/en"),
            ("/book/10/en", "utm_source=x", "/book/10/en"),
            ("/l/en", "p=0", "/language/en"),
            ("/a/100/en", "p=2&x=1", "/author/100/en?p=2"),
            ("/s", "q=dune&x=1", "/search?q=dune"),
            ("/n/7", "", "/new/7"),
            ("/isbn/0747532699", "", "/isbn/0747532699"),
            ("/book/0", "", "/book/0"),
            ("/s/style.000000000000.css", "", assets::STYLE_CSS),
            ("/", "", "/"),
        ] {
            assert_eq!(address(path, query), wanted, "{path}?{query}");
        }
    }
}
