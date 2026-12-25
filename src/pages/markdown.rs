use super::SITE;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{HeaderValue, Method, Uri, header, request::Parts},
    response::Response,
};
use htmd::HtmlToMarkdown;
use tower::ServiceExt;

const MARKDOWN: &str = "text/markdown";
const SKIPPED: [&str; 9] =
    ["button", "footer", "form", "head", "header", "img", "noscript", "script", "svg"];
const OWN_CACHE: HeaderValue = HeaderValue::from_static("private, max-age=3600");
const FIELDS: &str = "<table><tr><th>Field<th>Type<th>Description</tr>";
/// Markdown has no tables without a heading, so theirs is empty.
const UNTITLED: &str = "<table><tr><th><th></tr><tr><td>";

/// Answers with the page, as markdown if asked by `Accept` or an address with `.md`.
pub async fn serve(pages: Router, request: Request) -> Response {
    let (mut parts, body) = request.into_parts();
    let page = page_of(&parts.uri);
    let is_wanted = page.is_some() || prefers_markdown(&parts);
    let is_shared = page.is_some();
    if let Some(page) = page {
        parts.uri = page;
    }
    if is_wanted {
        parts.method = Method::GET;
        parts.headers.remove(header::IF_NONE_MATCH);
        if parts.uri.path() == "/docs" {
            parts.uri = Uri::from_static("/api");
        }
    }
    let address = markdown_address(&parts.uri);
    let answer = pages.oneshot(Request::from_parts(parts, body)).await;
    let mut response = answer.unwrap_or_else(|never| match never {});
    if is_shared {
        keep_markdown(&mut response);
    }
    if !is_html(&response) {
        return response;
    }
    if is_wanted {
        response = converted(response).await;
    }
    let headers = response.headers_mut();
    headers.append(header::VARY, HeaderValue::from_static("Accept"));
    if is_wanted && !is_shared {
        headers.insert(header::CACHE_CONTROL, OWN_CACHE);
    }
    if is_shared {
        headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    }
    let link = format!("<{address}>; rel=\"alternate\"; type=\"{MARKDOWN}\"");
    if let Ok(link) = HeaderValue::from_str(&link) {
        headers.append(header::LINK, link);
    }
    response
}

/// Leads redirects to the markdown of the other page.
fn keep_markdown(response: &mut Response) {
    let target = response.headers().get(header::LOCATION);
    let target = target.and_then(|target| target.to_str().ok()?.parse().ok());
    let Some(target) = target.filter(|target: &Uri| target.host().is_none()) else {
        return;
    };
    let target =
        HeaderValue::from_str(&markdown_address(&target)).expect("is an address");
    response.headers_mut().insert(header::LOCATION, target);
}

fn page_of(uri: &Uri) -> Option<Uri> {
    let path = uri.path().strip_suffix(".md")?;
    if path.starts_with("/.well-known/") {
        return None;
    }
    let path = if path == "/index" { "/" } else { path };
    let query = uri.query().map(|query| format!("?{query}")).unwrap_or_default();
    format!("{path}{query}").parse().ok()
}

fn markdown_address(uri: &Uri) -> String {
    let path = if uri.path() == "/" { "/index" } else { uri.path() };
    let query = uri.query().map(|query| format!("?{query}")).unwrap_or_default();
    format!("{path}.md{query}")
}

fn prefers_markdown(parts: &Parts) -> bool {
    let accepted = parts.headers.get(header::ACCEPT);
    let accepted = accepted.and_then(|value| value.to_str().ok()).unwrap_or_default();
    let quality = |wanted: &str| {
        let mut kinds = accepted.split(',').map(|kind| kind.split(';').map(str::trim));
        let mut found =
            kinds.find_map(|mut kind| (kind.next()? == wanted).then_some(kind))?;
        let quality = found.find_map(|detail| detail.strip_prefix("q=")?.parse().ok());
        Some(quality.unwrap_or(1.0))
    };
    let markdown: f32 = quality(MARKDOWN).unwrap_or_default();
    markdown > 0.0 && markdown >= quality("text/html").unwrap_or_default()
}

fn is_html(response: &Response) -> bool {
    let kind = response.headers().get(header::CONTENT_TYPE);
    kind.is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"))
}

async fn converted(response: Response) -> Response {
    let (mut parts, body) = response.into_parts();
    let page = to_bytes(body, usize::MAX).await.expect("pages are in memory");
    let markdown = from_html(&String::from_utf8_lossy(&page));
    let kind = HeaderValue::from_static("text/markdown; charset=utf-8");
    parts.headers.insert(header::CONTENT_TYPE, kind);
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.remove(header::ETAG);
    Response::from_parts(parts, Body::from(markdown))
}

fn from_html(page: &str) -> String {
    let page = page
        .replace("<th scope=row>", "<td>")
        .replace("<table class=\"stacked typed\">", FIELDS)
        .replace("<table class=stacked>\n<tr><td>", UNTITLED)
        .replace("<table><tr><td>", UNTITLED)
        .replace("<b>GET</b>", "GET")
        .replace("<b title=required>*</b>", " required")
        .replace("</a><a ", "</a><br><a ")
        .replace("</a>\n<a ", "</a><br><a ")
        .replace("</span><small>", "</span> – <small>")
        .replace("<small>", " <small>")
        .replace("</code><span>", "</code> <span>");
    let converter = HtmlToMarkdown::builder().skip_tags(SKIPPED.to_vec()).build();
    let markdown = converter.convert(&page).expect("pages are HTML");
    let markdown = markdown
        .replace("&#10;&#10;]", "]")
        .replace("&#10;&#10;", ": ")
        .replace("&#10;", " ")
        .replace("](/", &format!("]({SITE}/"));
    markdown.lines().map(|line| narrow(line) + "\n").collect()
}

/// Rows of tables without the spaces that line up their columns.
fn narrow(line: &str) -> String {
    if !line.starts_with('|') {
        return line.to_string();
    }
    let words = line.split_whitespace();
    let is_rule = |word: &str| word.len() > 3 && word.bytes().all(|byte| byte == b'-');
    let words = words.map(|word| if is_rule(word) { "---" } else { word });
    words.collect::<Vec<_>>().join(" ")
}
