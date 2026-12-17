use askama::Template;
use axum::{
    Router,
    extract::Path,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};

pub mod assets {
    #![allow(dead_code)]

    pub struct Asset {
        pub name: &'static str,
        pub extension: &'static str,
        pub plain: &'static [u8],
        pub brotli: Option<&'static [u8]>,
        pub gzip: Option<&'static [u8]>,
    }

    include!(concat!(env!("OUT_DIR"), "/assets/assets.rs"));
}

const PAGE_CACHE: &str = "public, max-age=3600, s-maxage=604800, \
    stale-while-revalidate=604800, stale-if-error=2592000";
const ASSET_CACHE: &str = "public, max-age=31536000, immutable";
const ROBOTS: &str = include_str!("../templates/robots.txt");

macro_rules! fixed_pages {
    ($($name:ident = $path:literal),* $(,)?) => {
        $(
            #[derive(Template)]
            #[template(path = $path)]
            struct $name;
        )*
    };
}

fixed_pages! {
    Home = "index.html",
    Api = "api.html",
    Docs = "docs.html",
    LostBooks = "lost-books.html",
    Edit = "edit.html",
    Review = "review.html",
    Missing = "404.html",
}

pub fn router() -> Router {
    Router::new()
        .route("/", get(|| fixed(Home)))
        .route("/api", get(|| fixed(Api)))
        .route("/docs", get(|| fixed(Docs)))
        .route("/lost-books", get(|| fixed(LostBooks)))
        .route("/edit", get(|| fixed(Edit)))
        .route("/review", get(|| fixed(Review)))
        .route("/robots.txt", get(|| async { cached(ROBOTS.into_response()) }))
        .route("/s/{file}", get(asset))
        .route("/books", get(|| async { Redirect::permanent("/") }))
        .route(
            "/books/sitemap.xml",
            get(|| async { Redirect::permanent("/sitemap.xml") }),
        )
        .route("/books/sitemap/{file}", get(old_sitemap))
        .fallback(|| async { not_found() })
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

fn cached(mut response: Response) -> Response {
    let policy = HeaderValue::from_static(PAGE_CACHE);
    response.headers_mut().insert(header::CACHE_CONTROL, policy);
    response
}

pub fn not_found() -> Response {
    (StatusCode::NOT_FOUND, render(Missing)).into_response()
}

async fn old_sitemap(Path(file): Path<String>) -> Redirect {
    Redirect::permanent(&format!("/sitemap/{file}"))
}

async fn asset(Path(file): Path<String>, headers: HeaderMap) -> Response {
    let found = assets::ASSETS.iter().find(|asset| asset.name == file);
    let Some(asset) = found else { return not_found() };
    let accepted = headers.get(header::ACCEPT_ENCODING);
    let accepted = accepted.and_then(|value| value.to_str().ok()).unwrap_or_default();
    let (encoding, body) = match (asset.brotli, asset.gzip) {
        (Some(brotli), _) if accepted.contains("br") => (Some("br"), brotli),
        (_, Some(gzip)) if accepted.contains("gzip") => (Some("gzip"), gzip),
        _ => (None, asset.plain),
    };
    let mut response = (
        [
            (header::CONTENT_TYPE, content_type(asset.extension)),
            (header::CACHE_CONTROL, ASSET_CACHE),
            (header::VARY, "Accept-Encoding"),
        ],
        body,
    )
        .into_response();
    if let Some(encoding) = encoding {
        let encoding = HeaderValue::from_static(encoding);
        response.headers_mut().insert(header::CONTENT_ENCODING, encoding);
    }
    response
}

fn content_type(extension: &str) -> &'static str {
    match extension {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "avif" => "image/avif",
        "webp" => "image/webp",
        "jpg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}
