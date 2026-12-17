use askama::Template;
use axum::{
    Router,
    extract::{Path, Request},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};

pub mod assets;

const PAGE_CACHE: &str = "public, max-age=3600, s-maxage=604800, \
    stale-while-revalidate=604800, stale-if-error=2592000";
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
        .route("/s/{file}", get(assets::asset))
        .route("/books", get(|| async { Redirect::permanent("/") }))
        .route(
            "/books/sitemap.xml",
            get(|| async { Redirect::permanent("/sitemap.xml") }),
        )
        .route("/books/sitemap/{file}", get(old_sitemap))
        .fallback(|| async { not_found() })
        .layer(middleware::from_fn(one_address))
}

async fn one_address(request: Request, next: Next) -> Response {
    let uri = request.uri();
    let wanted = address(uri.path(), uri.query().unwrap_or_default());
    if uri.path_and_query().is_some_and(|given| given.as_str() == wanted) {
        return next.run(request).await;
    }
    cached((StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, wanted)]).into_response())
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
    let path = segments.collect::<Vec<_>>().join("/");
    let known: &[&str] = match path.as_str() {
        "/s" => &["q", "p"],
        "/random" => &[],
        _ if path.starts_with("/b/") || path.starts_with("/isbn/") => &[],
        _ => &["p"],
    };
    let parameters = query.split('&').filter(|parameter| {
        let name = parameter.split('=').next().unwrap_or_default();
        known.contains(&name) && *parameter != "p=0"
    });
    let query = parameters.collect::<Vec<_>>().join("&");
    if query.is_empty() { path } else { format!("{path}?{query}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_have_one_address() {
        for (path, query, wanted) in [
            ("/b/010/en/", "", "/b/10/en"),
            ("/b/10/en", "utm_source=x", "/b/10/en"),
            ("/l/en", "p=0", "/l/en"),
            ("/a/100/en", "p=2&x=1", "/a/100/en?p=2"),
            ("/s", "q=dune&x=1", "/s?q=dune"),
            ("/isbn/0747532699", "", "/isbn/0747532699"),
            ("/b/0", "", "/b/0"),
            ("/", "", "/"),
        ] {
            assert_eq!(address(path, query), wanted, "{path}?{query}");
        }
    }
}
