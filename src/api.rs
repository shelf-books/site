use crate::data::FactKind;
use crate::data::{self, Snapshot};
use crate::edits::hex;
use crate::purge::API;
use crate::views::{
    Answer as ViewAnswer, Error, MAX_BOOKS, Options, Sort, check_isbn, fact_kind,
};
use axum::{
    Extension, Json, Router,
    body::{Body, to_bytes},
    extract::{MatchedPath, Path, Query, RawQuery, Request},
    http::{HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use books::isbn::{isbn_key, isbn13};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt::Display,
    str::FromStr,
    sync::{Arc, LazyLock},
};

const MAX_PAGE: u32 = 50;
const MAX_LIMIT: u32 = 250;
const MAX_SIMILAR: u32 = 50;
const MAX_NAMES: u32 = 20;
const DEFAULT_LIMIT: u32 = 20;
const MAX_IDS: usize = 100;
const MAX_SEEDS: usize = 10;
const PAGE_CACHE: &str = "public, max-age=3600, s-maxage=604800, \
    stale-while-revalidate=604800, stale-if-error=2592000";
const API_CACHE: &str = "public, max-age=3600, s-maxage=3600, \
    stale-while-revalidate=86400, stale-if-error=2592000";
pub const OPENAPI: &str = include_str!("openapi.json");
static SPECIFICATION: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(OPENAPI).expect("the description is JSON"));
pub const CACHE_TAG: HeaderName = HeaderName::from_static("cache-tag");

type Answer = Result<Response, Error>;
type Loaded = Extension<Arc<Snapshot>>;
type Given = Query<Parameters>;

pub fn router() -> Router {
    let api = Router::new()
        .route("/search", get(search))
        .route("/suggest", get(suggest))
        .route("/works", get(works))
        .route("/works/{id}", get(work))
        .route("/similar/{id}", get(similar))
        .route("/recommend", get(recommend))
        .route("/random", get(random))
        .route("/authors", get(search_authors))
        .route("/authors/{id}", get(author))
        .route("/authors/{id}/works", get(author_works))
        .route("/series", get(search_series))
        .route("/series/{id}", get(series))
        .route("/isbn", get(isbns))
        .route("/isbn/{isbn}", get(isbn))
        .route("/isbn/{isbn}/check", get(isbn_check))
        .route("/languages", get(languages))
        .route("/tags", get(tags))
        .route("/tags/{slug}", get(tag))
        .route("/catalogue/{language}", get(catalogue))
        .route("/facts/find", get(find_facts))
        .route("/facts/suspects", get(suspects))
        .route("/facts/{kind}/{id}", get(facts));
    Router::new()
        .nest("/api/v1", api)
        .route(
            "/api/{*path}",
            get(|| async { Error::not_found("Endpoint").into_response() }),
        )
        .route("/suggest", get(suggest))
        .layer(middleware::from_fn(prepare))
        .route("/openapi.json", get(openapi))
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::BAD_REQUEST);
        let error = json!({ "code": self.code, "message": self.message });
        (status, Json(json!({ "error": error }))).into_response()
    }
}

fn unavailable() -> Response {
    let message = "Catalogue is loading".to_string();
    Error { status: 503, code: "unavailable", message }.into_response()
}

async fn prepare(mut request: Request, next: Next) -> Response {
    let uri = request.uri();
    let path = address(uri.path());
    if uri.path() != path {
        let query = uri.query().map(|query| format!("?{query}")).unwrap_or_default();
        return cached(moved(path + &query), PAGE_CACHE);
    }
    let given = Given::try_from_uri(uri).map(|Query(given)| given).unwrap_or_default();
    let Some(snapshot) = data::current() else {
        return unavailable();
    };
    let known = request.headers().get(header::IF_NONE_MATCH).cloned();
    let route = request.extensions().get::<MatchedPath>().cloned();
    request.extensions_mut().insert(snapshot);
    let mut response = next.run(request).await;
    if let Some(fields) = given.fields.filter(|fields| !fields.is_empty())
        && response.status() == StatusCode::OK
    {
        let route = route.as_ref().map(MatchedPath::as_str).unwrap_or_default();
        if let Err(error) = check_fields(route, &fields) {
            return error.into_response();
        }
        let headers = response.headers().clone();
        response = only(&fields, response).await;
        response.headers_mut().extend(headers);
    }
    let headers = response.headers_mut();
    let tags = headers.get(CACHE_TAG).and_then(|tags| tags.to_str().ok());
    let tags = tags.map_or(API.to_string(), |tags| format!("{API},{tags}"));
    headers.insert(CACHE_TAG, HeaderValue::from_str(&tags).expect("tags are a header"));
    if headers.contains_key(header::CACHE_CONTROL) {
        return response;
    }
    let status = response.status();
    if status == StatusCode::OK {
        return versioned(known, cached(response, API_CACHE)).await;
    }
    match status.is_success() || status.is_redirection() {
        true => cached(response, API_CACHE),
        false => response,
    }
}

pub async fn versioned(known: Option<HeaderValue>, response: Response) -> Response {
    let (mut parts, body) = response.into_parts();
    let content = to_bytes(body, usize::MAX).await.expect("answers are in memory");
    let version = format!("W/\"{}\"", hex(&Sha256::digest(&content)[..8]));
    let known = known.as_ref().and_then(|known| known.to_str().ok()).unwrap_or_default();
    let is_known = known.split(',').any(|known| known.trim() == version);
    let version = HeaderValue::from_str(&version).expect("version is a header");
    parts.headers.insert(header::ETAG, version);
    if !is_known {
        return Response::from_parts(parts, Body::from(content));
    }
    parts.status = StatusCode::NOT_MODIFIED;
    parts.headers.remove(header::CONTENT_TYPE);
    Response::from_parts(parts, Body::empty())
}

fn cached(mut response: Response, policy: &'static str) -> Response {
    let policy = HeaderValue::from_static(policy);
    response.headers_mut().insert(header::CACHE_CONTROL, policy);
    response
}

fn moved(target: String) -> Response {
    (StatusCode::MOVED_PERMANENTLY, [(header::LOCATION, target)]).into_response()
}

fn address(path: &str) -> String {
    let is_isbn = path.starts_with("/api/v1/isbn/");
    let segments = path.trim_end_matches('/').split('/').map(|segment| {
        let is_number = segment.bytes().all(|byte| byte.is_ascii_digit());
        match segment.trim_start_matches('0') {
            "" if is_number && !segment.is_empty() => "0",
            number if is_number && !is_isbn => number,
            _ => segment,
        }
    });
    segments.collect::<Vec<_>>().join("/")
}

fn inner<'a>(schema: &'a Value, name: &str) -> Option<&'a Value> {
    if let Some(reference) = schema["$ref"].as_str() {
        let schema = SPECIFICATION.pointer(reference.trim_start_matches('#'))?;
        return inner(schema, name);
    }
    if schema["items"].is_object() {
        return inner(&schema["items"], name);
    }
    let parts = schema["allOf"].as_array().into_iter().flatten();
    let mut parts = parts.filter_map(|part| inner(part, name));
    schema["properties"].get(name).or_else(|| parts.next())
}

fn check_fields(route: &str, fields: &str) -> Result<(), Error> {
    let answer = &SPECIFICATION["paths"][route]["get"]["responses"]["200"];
    let answer = &answer["content"]["application/json"];
    let schema = &answer["schema"];
    let schema = inner(schema, "results").unwrap_or(schema);
    let is_known =
        |field: &str| field.trim().split('.').try_fold(schema, inner).is_some();
    if schema.is_null() || fields.split(',').any(is_known) {
        return Ok(());
    }
    let message = "fields names nothing this answer has. A dot leads to inner fields, \
        like book.title. All are in https://shlf.bid/openapi.json";
    Err(Error::invalid(message))
}

async fn only(fields: &str, response: Response) -> Response {
    let (_, body) = response.into_parts();
    let content = to_bytes(body, usize::MAX).await.expect("answers are in memory");
    let mut answer: Value = serde_json::from_slice(&content).expect("answers are JSON");
    let fields = fields.split(',').map(|field| field.trim().split('.').collect());
    let fields: Vec<Vec<&str>> = fields.collect();
    let fields: Vec<&[&str]> = fields.iter().map(Vec::as_slice).collect();
    match answer.get_mut("results") {
        Some(results) => *results = pick(results.take(), &fields),
        None => answer = pick(answer, &fields),
    }
    Json(answer).into_response()
}

fn pick(value: Value, fields: &[&[&str]]) -> Value {
    match value {
        Value::Array(items) => items.into_iter().map(|item| pick(item, fields)).collect(),
        Value::Object(object) => {
            let picked = object.into_iter().filter_map(|(name, value)| {
                let inside = fields.iter().filter_map(|field| {
                    let (first, rest) = field.split_first()?;
                    (*first == name).then_some(rest)
                });
                let inside: Vec<&[&str]> = inside.collect();
                if inside.is_empty() {
                    return None;
                }
                let is_whole = inside.iter().any(|rest| rest.is_empty());
                Some((name, if is_whole { value } else { pick(value, &inside) }))
            });
            Value::Object(picked.collect())
        }
        value => value,
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Parameters {
    q: String,
    page: Option<String>,
    cursor: Option<String>,
    limit: Option<String>,
    language: Option<String>,
    author: Option<String>,
    tag: Option<String>,
    year_from: Option<String>,
    year_to: Option<String>,
    cover: Option<String>,
    sort: Option<String>,
    ids: Option<String>,
    isbns: Option<String>,
    site: Option<String>,
    kind: Option<String>,
    id: Option<String>,
    check: Option<String>,
    fields: Option<String>,
}

fn number<T: FromStr + Display>(name: &str, text: &str) -> Result<T, Error> {
    let number = text.parse::<T>().ok().filter(|number| number.to_string() == text);
    number.ok_or_else(|| Error::invalid(format!("{name} must be a number")))
}

fn within(name: &str, text: &str, max: u32) -> Result<u32, Error> {
    let number = number::<u64>(name, text)?;
    let number = u32::try_from(number).ok().filter(|number| (1..=max).contains(number));
    number.ok_or_else(|| Error::invalid(format!("{name} must be 1-{max}")))
}

fn listed<'a>(name: &str, text: &'a Option<String>) -> Result<Vec<&'a str>, Error> {
    let items = text.as_deref().unwrap_or_default().split(',').map(str::trim);
    let items: Vec<&str> = items.filter(|item| !item.is_empty()).collect();
    match items.len() {
        1..=MAX_IDS => Ok(items),
        _ => Err(Error::invalid(format!("{name} needs 1-{MAX_IDS} values"))),
    }
}

fn sort(text: Option<&str>) -> Result<Option<Sort>, Error> {
    Ok(Some(match text {
        None => return Ok(None),
        Some("popular") => Sort::Popular,
        Some("year") => Sort::Year,
        Some("newest") => Sort::Newest,
        Some("title") => Sort::Title,
        Some("rating") => Sort::Rating,
        Some(_) => {
            let names = "popular, year, newest, title, rating";
            return Err(Error::invalid(format!("sort must be one of {names}")));
        }
    }))
}

impl Parameters {
    fn options(&self, max_limit: u32) -> Result<Options<'_>, Error> {
        let number = |name: &str, text: &Option<String>| {
            text.as_deref().map(|text| number::<u32>(name, text)).transpose()
        };
        let limit = self.limit.as_deref();
        let limit = limit.map(|limit| within("limit", limit, max_limit)).transpose()?;
        let cover = match self.cover.as_deref() {
            None => None,
            Some("true") => Some(true),
            Some("false") => Some(false),
            Some(_) => return Err(Error::invalid("cover must be true or false")),
        };
        Ok(Options {
            language: self.language.as_deref(),
            author: number("author", &self.author)?,
            tag: self.tag.as_deref(),
            year_from: number("year_from", &self.year_from)?,
            year_to: number("year_to", &self.year_to)?,
            cover,
            sort: sort(self.sort.as_deref())?,
            limit,
            ..Options::default()
        })
    }

    fn paged(&self) -> Result<Options<'_>, Error> {
        let options = self.options(MAX_LIMIT)?;
        if let Some(cursor) = self.cursor.as_deref() {
            return Ok(Options { cursor: Some(number("cursor", cursor)?), ..options });
        }
        let page = within("page", self.page.as_deref().unwrap_or("1"), MAX_PAGE)?;
        match page * options.limit.unwrap_or(DEFAULT_LIMIT) <= MAX_BOOKS as u32 {
            true => Ok(Options { page: Some(page), ..options }),
            false => Err(Error::invalid(format!("page * limit must be 1-{MAX_BOOKS}"))),
        }
    }

    fn ids(&self) -> Result<Vec<u32>, Error> {
        listed("ids", &self.ids)?.into_iter().map(|id| number("ids", id)).collect()
    }
}

fn body(answer: impl Serialize) -> Answer {
    Ok(Json(answer).into_response())
}

fn tagged(answer: ViewAnswer<impl Serialize>, tag: String) -> Answer {
    let mut response = body(answer?)?;
    let tag = HeaderValue::from_str(&tag).expect("tag is a header");
    response.headers_mut().insert(CACHE_TAG, tag);
    Ok(response)
}

fn results(results: impl Serialize) -> Answer {
    body(json!({ "results": results }))
}

fn other_address(
    kind: &str,
    id: u32,
    current: Option<u32>,
    rest: &str,
    query: Option<String>,
) -> Option<Response> {
    let to = current.filter(|&current| current != id)?;
    let query = query.map(|query| format!("?{query}")).unwrap_or_default();
    Some(moved(format!("/api/v1/{kind}/{to}{rest}{query}")))
}

async fn search(Extension(data): Loaded, Query(given): Given) -> Answer {
    let options = given.paged()?;
    let limit = options.limit.unwrap_or(DEFAULT_LIMIT);
    if options
        .cursor
        .is_some_and(|cursor| cursor.saturating_add(limit) > MAX_BOOKS as u32)
    {
        return Err(Error::invalid(format!("cursor + limit must be 1-{MAX_BOOKS}")));
    }
    body(data.search(&given.q, options)?)
}

async fn suggest(Extension(data): Loaded, Query(given): Given) -> Answer {
    let suggestions = data.suggest(&given.q, given.options(MAX_LIMIT)?)?;
    body(json!({ "suggestions": suggestions }))
}

async fn works(Extension(data): Loaded, Query(given): Given) -> Answer {
    body(data.works(&listed("ids", &given.ids)?, given.options(MAX_LIMIT)?)?)
}

async fn work(
    Extension(data): Loaded,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Query(given): Given,
) -> Answer {
    let id = number("work id", &id)?;
    if let Some(moved) = other_address("works", id, data.current_work(id), "", query) {
        return Ok(moved);
    }
    tagged(data.work(id, given.options(MAX_LIMIT)?), format!("w{id}"))
}

async fn similar(
    Extension(data): Loaded,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Query(given): Given,
) -> Answer {
    let id = number("work id", &id)?;
    if let Some(moved) = other_address("similar", id, data.current_work(id), "", query) {
        return Ok(moved);
    }
    results(data.similar(id, given.options(MAX_SIMILAR)?)?)
}

async fn recommend(Extension(data): Loaded, Query(given): Given) -> Answer {
    let ids = given.ids()?;
    if ids.len() > MAX_SEEDS {
        return Err(Error::invalid(format!("ids needs 1-{MAX_SEEDS} values")));
    }
    results(data.recommend(&ids, given.options(MAX_SIMILAR)?)?)
}

async fn random(Extension(data): Loaded, Query(given): Given) -> Answer {
    let seed = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0);
    let book = data.random(given.options(MAX_LIMIT)?, seed)?;
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(book)).into_response())
}

async fn search_authors(Extension(data): Loaded, Query(given): Given) -> Answer {
    results(data.search_authors(&given.q, given.options(MAX_NAMES)?)?)
}

async fn author(
    Extension(data): Loaded,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Query(given): Given,
) -> Answer {
    let id = number("author id", &id)?;
    if let Some(moved) = other_address("authors", id, data.current_author(id), "", query)
    {
        return Ok(moved);
    }
    tagged(data.author(id, given.options(MAX_LIMIT)?), format!("a{id}"))
}

async fn author_works(
    Extension(data): Loaded,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Query(given): Given,
) -> Answer {
    let id = number("author id", &id)?;
    let current = data.current_author(id);
    if let Some(moved) = other_address("authors", id, current, "/works", query) {
        return Ok(moved);
    }
    tagged(data.author_works(id, given.paged()?), format!("a{id}"))
}

async fn search_series(Extension(data): Loaded, Query(given): Given) -> Answer {
    results(data.search_series(&given.q, given.options(MAX_NAMES)?)?)
}

async fn series(
    Extension(data): Loaded,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Query(given): Given,
) -> Answer {
    let id = number("series id", &id)?;
    if let Some(moved) = other_address("series", id, data.current_series(id), "", query) {
        return Ok(moved);
    }
    tagged(data.series(id, given.options(MAX_LIMIT)?), format!("s{id}"))
}

async fn isbn(Extension(data): Loaded, Path(isbn): Path<String>) -> Answer {
    let book = data.isbn(&isbn)?;
    body(json!({ "isbn": isbn_key(&isbn).map(isbn13), "book": book }))
}

async fn isbns(Extension(data): Loaded, Query(given): Given) -> Answer {
    body(data.isbns(&listed("isbns", &given.isbns)?))
}

async fn isbn_check(Path(isbn): Path<String>) -> Answer {
    body(check_isbn(&isbn))
}

async fn facts(
    Extension(data): Loaded,
    Path((kind, id)): Path<(String, String)>,
    Query(given): Given,
) -> Answer {
    let kind = match kind.as_str() {
        "works" => FactKind::Book,
        "authors" => FactKind::Author,
        "series" => FactKind::Series,
        _ => return Err(Error::not_found("Endpoint")),
    };
    let id = number("id", &id)?;
    body(data.facts(kind, id, given.site.as_deref())?)
}

async fn find_facts(Extension(data): Loaded, Query(given): Given) -> Answer {
    let site = required("site", &given.site)?;
    let kind = given.kind.as_deref().map(entry_kind).transpose()?;
    results(data.find_facts(site, kind, required("id", &given.id)?)?)
}

async fn suspects(Extension(data): Loaded, Query(given): Given) -> Answer {
    let kind = given.kind.as_deref().map(entry_kind).transpose()?;
    let limit = given.limit.as_deref().map(|limit| within("limit", limit, MAX_LIMIT));
    let limit = limit.transpose()?.unwrap_or(DEFAULT_LIMIT);
    let start = given.cursor.as_deref().map(|start| number("cursor", start));
    let start = start.transpose()?.unwrap_or_default();
    body(data.suspects(kind, given.check.as_deref(), start, limit)?)
}

fn entry_kind(name: &str) -> Result<FactKind, Error> {
    fact_kind(name).ok_or_else(|| Error::invalid("kind must be work, author or series"))
}

fn required<'a>(name: &str, value: &'a Option<String>) -> Result<&'a str, Error> {
    let value = value.as_deref().filter(|value| !value.is_empty());
    value.ok_or_else(|| Error::invalid(format!("{name} is required")))
}

async fn languages(Extension(data): Loaded) -> Answer {
    body(json!({ "languages": data.languages() }))
}

async fn tags(Extension(data): Loaded, Query(given): Given) -> Answer {
    body(json!({ "tags": data.tags(given.options(MAX_LIMIT)?)? }))
}

async fn tag(
    Extension(data): Loaded,
    Path(slug): Path<String>,
    Query(_): Given,
) -> Answer {
    body(data.tag(&slug)?)
}

async fn catalogue(
    Extension(data): Loaded,
    Path(code): Path<String>,
    Query(given): Given,
) -> Answer {
    body(data.catalogue(&code, given.paged()?)?)
}

async fn openapi() -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, PAGE_CACHE),
        (CACHE_TAG, crate::purge::CATALOGUE),
    ];
    (headers, OPENAPI).into_response()
}
