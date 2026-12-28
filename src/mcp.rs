// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::{edits::Edits, texts::Texts};
use axum::{Router, body::Body, body::to_bytes, http::header, response::Response};
use base64::{Engine, engine::general_purpose::STANDARD};
use http::{Request, request::Parts};
use rmcp::{
    ServerHandler,
    handler::server::{tool::Extension, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig,
    },
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService,
        session::never::NeverSessionManager,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

const INSTRUCTIONS: &str = "The Shelf book catalogue: %b books and %a \
    authors in 33 languages, with series in reading order, ISBNs, editions, covers, \
    similar books and the facts book websites state about them. Every tool answers what \
    the API at https://shlf.bid/api answers. Find ids with search, then use get. Pages \
    are https://shlf.bid/book/{id}, /author/{id} and /series/{id}. Anyone may improve \
    the catalogue: read a page with get_page, then send changes with suggest_edits, with \
    a source for each. They wait for review and show on the pages once taken.";
const MAX_ANSWER: usize = 4 << 20;
const MAX_REDIRECTS: usize = 3;

#[derive(Clone)]
pub struct Tools {
    edits: Arc<Edits>,
    api: Router,
}

#[derive(Serialize, Deserialize, JsonSchema, Default)]
struct Filters {
    #[schemars(description = "Catalogue language code like 'en' or 'de'")]
    language: Option<String>,
    #[schemars(description = "Only books of this author id")]
    author: Option<u32>,
    #[schemars(description = "Only books with this tag slug, see catalogue_info tags. \
        Several with commas must all fit, - leaves books out: fantasy,-romance")]
    tag: Option<String>,
    #[schemars(description = "First published in or after this year")]
    year_from: Option<u32>,
    #[schemars(description = "First published in or before this year")]
    year_to: Option<u32>,
    #[schemars(description = "Only books with or without a cover")]
    cover: Option<bool>,
    #[schemars(description = "popular, year, newest, title, rating or random")]
    sort: Option<String>,
    #[schemars(description = "Page from 1 to 50")]
    page: Option<u32>,
    #[schemars(description = "Results a page, 20 if left out")]
    limit: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct Search {
    #[schemars(
        description = "Title, author, series or ISBN, for example 'dune herbert'"
    )]
    query: String,
    #[schemars(description = "books (default), authors or series")]
    kind: Option<String>,
    #[serde(flatten)]
    filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
struct Get {
    #[schemars(description = "book, author, series, isbn or editions (of a book, \
        page by page)")]
    kind: String,
    #[schemars(
        description = "Ids, or ISBNs for kind isbn; up to 100, one for series and editions"
    )]
    ids: Vec<String>,
    #[schemars(description = "Language code for titles and descriptions, like 'en'")]
    language: Option<String>,
    #[schemars(description = "For editions: the next of the last answer")]
    cursor: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct List {
    #[schemars(
        description = "author (all books of ids[0]), similar (books like ids[0]), \
        recommend (for readers of up to 10 ids, each with a reason), random (one book) or language (the \
        whole catalogue of filters.language, page by page)"
    )]
    list: String,
    #[schemars(description = "Author or book ids, as the list needs")]
    ids: Option<Vec<u32>>,
    #[serde(flatten)]
    filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
struct Info {
    #[schemars(description = "languages (with book counts), tags (of a language), \
        isbn_check (invalid lists it if it is wrong, \
        else both forms) or editing (every editable \
        field and how to add, change, remove, detach, merge and place in a series)")]
    about: String,
    #[schemars(description = "Language code for tags")]
    language: Option<String>,
    #[schemars(description = "ISBN for isbn_check")]
    isbn: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Crawled {
    #[schemars(description = "work, author or series; work if left out with id, all \
        three with site_id")]
    kind: Option<String>,
    #[schemars(description = "Catalogue id, to get what every site states about it")]
    id: Option<u32>,
    #[schemars(description = "Only this site, like goodreads, hardcover, wikidata, \
        fantlab or isfdb")]
    site: Option<String>,
    #[schemars(description = "The site's own id, like Q313649 for wikidata, to find \
        every catalogue entry it is attached to; needs site")]
    site_id: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Suspicious {
    #[schemars(description = "birth_dates, death_dates, died_before_born, \
        award_before_publication, original_title_is_series, shared_record or \
        broken_text; all if left out")]
    check: Option<String>,
    #[schemars(description = "work or author, both if left out")]
    kind: Option<String>,
    #[schemars(description = "The next of the last answer, to go on from there")]
    cursor: Option<String>,
    #[schemars(description = "Results a page from 1 to 250, 20 if left out")]
    limit: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct Page {
    #[schemars(description = "work, author, series or new")]
    kind: String,
    #[schemars(description = "Id of the book, author or series")]
    id: String,
    #[schemars(
        description = "Language code of the page, like 'en'; its first if left out"
    )]
    language: Option<String>,
    #[schemars(description = "Whether to list the editions of a book, true if left out")]
    include_editions: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
struct Suggestion {
    #[schemars(description = "1 to 50 changes as defined by \
        https://shlf.bid/edit.schema.json, for example {\"kind\": \"work\", \"id\": 12, \
        \"field\": \"setting_place\", \"value\": \"Lisbon\", \"source\": \
        \"https://en.wikipedia.org/wiki/...\"}. An empty value with old removes old")]
    edits: Vec<Value>,
    #[schemars(description = "Short note for the reviewer, up to 500 characters")]
    note: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct Status {
    #[schemars(description = "Batch name from the answer of suggest_edits")]
    batch: String,
}

#[derive(Deserialize, JsonSchema)]
struct Image {
    #[schemars(description = "JPEG, PNG, WebP or GIF file as base64, up to 8 MB")]
    base64: String,
}

pub fn service(edits: Arc<Edits>) -> StreamableHttpService<Tools, NeverSessionManager> {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();
    let api = crate::api::router();
    let tools = move || Ok(Tools { edits: edits.clone(), api: api.clone() });
    StreamableHttpService::new(tools, NeverSessionManager::default().into(), config)
}

#[tool_router]
impl Tools {
    #[tool(
        description = "Search books, authors or series by words, with filters for \
            books. Answers ids, titles, authors, years and how widely read",
        annotations(
            title = "Search",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search(&self, Parameters(search): Parameters<Search>) -> CallToolResult {
        let path = match search.kind.as_deref() {
            Some("authors") => "/api/v1/authors",
            Some("series") => "/api/v1/series",
            _ => "/api/v1/search",
        };
        let mut parameters = json!(search.filters);
        parameters["q"] = json!(search.query);
        self.call(path, &parameters).await
    }

    #[tool(
        description = "Everything about books, an author, a series or the books with \
            ISBNs: descriptions, series, subjects, awards, editions, links and more",
        annotations(
            title = "Get",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get(&self, Parameters(get): Parameters<Get>) -> CallToolResult {
        let parameters = json!({ "language": get.language, "cursor": get.cursor });
        let path = match (get.kind.as_str(), get.ids.as_slice()) {
            (_, []) => return failed("ids needs at least one value"),
            ("book", [id]) => format!("/api/v1/works/{}", segment(id)),
            ("author", [id]) => format!("/api/v1/authors/{}", segment(id)),
            ("series", [id]) => format!("/api/v1/series/{}", segment(id)),
            ("isbn", [isbn]) => format!("/api/v1/isbn/{}", segment(isbn)),
            ("editions", [id]) => format!("/api/v1/works/{}/editions", segment(id)),
            ("book", ids) => format!("/api/v1/works?ids={}", segment(&ids.join(","))),
            ("author", ids) => format!("/api/v1/authors?ids={}", segment(&ids.join(","))),
            ("isbn", isbns) => {
                format!("/api/v1/isbn?isbns={}", segment(&isbns.join(",")))
            }
            ("series" | "editions", _) => {
                return failed("Series and editions one at a time");
            }
            _ => return failed("kind must be book, author, series, isbn or editions"),
        };
        self.call(&path, &parameters).await
    }

    #[tool(
        description = "Lists of books: all of an author, similar ones, recommendations \
            for readers of some books, a random one, or a whole language catalogue",
        annotations(
            title = "List books",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_books(&self, Parameters(list): Parameters<List>) -> CallToolResult {
        let ids = list.ids.unwrap_or_default();
        let first = ids.first().copied().unwrap_or_default();
        let mut parameters = json!(list.filters);
        let path = match list.list.as_str() {
            "author" => format!("/api/v1/authors/{first}/works"),
            "random" => {
                parameters["sort"] = json!("random");
                parameters["limit"] = json!(list.filters.limit.unwrap_or(1));
                "/api/v1/search".to_string()
            }
            "similar" | "recommend" => {
                let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
                parameters["ids"] = json!(ids.join(","));
                "/api/v1/recommend".to_string()
            }
            "language" if list.filters.language.is_none() => {
                return failed("language needs filters.language");
            }
            "language" => "/api/v1/search".to_string(),
            _ => {
                return failed(
                    "list must be author, similar, recommend, random or language",
                );
            }
        };
        self.call(&path, &parameters).await
    }

    #[tool(
        description = "The languages of the catalogue, the tags of a language, or a \
            check of an ISBN",
        annotations(
            title = "Catalogue information",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn catalogue_info(&self, Parameters(info): Parameters<Info>) -> CallToolResult {
        let path = match info.about.as_str() {
            "editing" => return CallToolResult::structured(crate::edits::guide()),
            "languages" => "/api/v1/languages".to_string(),
            "tags" => "/api/v1/tags".to_string(),
            "isbn_check" => "/api/v1/isbn".to_string(),
            _ => return failed("about must be languages, tags, isbn_check or editing"),
        };
        self.call(&path, &json!({ "language": info.language, "isbns": info.isbn })).await
    }

    #[tool(
        description = "What book websites state about a book, author or series, site by \
            site with their ids, addresses and how many sites agree on each fact. With \
            site and site_id instead of id it finds every catalogue entry that record is \
            attached to, like all authors linked to wikidata Q313649: more than one \
            usually means a wrong merge",
        annotations(
            title = "Facts from book websites",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn crawled_facts(
        &self,
        Parameters(wanted): Parameters<Crawled>,
    ) -> CallToolResult {
        if let Some(site_id) = wanted.site_id {
            let parameters =
                json!({ "site": wanted.site, "kind": wanted.kind, "id": site_id });
            return self.call("/api/v1/facts", &parameters).await;
        }
        let kind = wanted.kind.as_deref().unwrap_or("work");
        let id = wanted.id.unwrap_or_default();
        let path = format!("/api/v1/facts/{}/{id}", segment(kind));
        self.call(&path, &json!({ "site": wanted.site })).await
    }

    #[tool(
        description = "Books and authors whose facts from book websites look wrong, \
            found when the crawler last wrote its facts: records with different birth or \
            death years, awards before the book, a series name as original title, one \
            record on several entries, broken letters. A hint, not proof: check with \
            get_page and a source, then use suggest_edits",
        annotations(
            title = "List suspects",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_suspects(
        &self,
        Parameters(wanted): Parameters<Suspicious>,
    ) -> CallToolResult {
        self.call("/api/v1/facts/suspects", &json!(wanted)).await
    }

    #[tool(
        description = "What a page shows now, field by field, with its editions: the \
            values suggest_edits changes. A value from a book website has the address of \
            that record as source; without one it is from the catalogue or an edit. \
            catalogue_release names the catalogue the page was built from",
        annotations(
            title = "Read a page for editing",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_page(&self, Parameters(page): Parameters<Page>) -> CallToolResult {
        let Ok(id) = page.id.parse() else {
            return failed("The id is a number, like \"12\".");
        };
        let language = page.language.unwrap_or_default();
        let editions = page.include_editions.unwrap_or(true);
        result(self.edits.page(&page.kind, id, &language, editions)).await
    }

    #[tool(
        description = "Suggest changes to books, authors, series, editions or new books. \
            Read catalogue_info about editing first for the fields and rules. Each needs \
            a source address where possible. Edits that fail come back by index with the \
            reason and the current value; the rest wait for review under the batch name \
            in the answer (see edit_status), which also gives the batches left today",
        annotations(
            title = "Suggest edits",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn suggest_edits(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(suggestion): Parameters<Suggestion>,
    ) -> CallToolResult {
        let edits = Value::Array(suggestion.edits);
        let note = suggestion.note.unwrap_or_default();
        result(self.edits.suggest(&parts.headers, edits, note).await).await
    }

    #[tool(
        description = "What became of a batch sent with suggest_edits: which of its kept \
            edits are still waiting, taken, or taken and undone later. Indices count the \
            kept edits from 0 in their order. Dropped edits are in none of them",
        annotations(
            title = "Edit status",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn edit_status(
        &self,
        Parameters(status): Parameters<Status>,
    ) -> CallToolResult {
        result(self.edits.status(status.batch.trim()).await).await
    }

    #[tool(
        description = "Upload a cover or author photo. Answers its name, to be sent as \
            the value of a cover or photo edit",
        annotations(
            title = "Upload an image",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn upload_image(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(image): Parameters<Image>,
    ) -> CallToolResult {
        let Ok(bytes) = STANDARD.decode(image.base64.trim()) else {
            return failed("This is not base64.");
        };
        result(self.edits.upload(&parts.headers, bytes.into()).await).await
    }
}

impl Tools {
    async fn call(&self, path: &str, parameters: &Value) -> CallToolResult {
        let mut address = with_query(path, parameters);
        for _ in 0..MAX_REDIRECTS {
            let request = Request::get(&address).body(Body::empty()).expect("a request");
            let Ok(response) = self.api.clone().oneshot(request).await;
            let location = response.headers().get(header::LOCATION);
            let Some(location) = location.and_then(|location| location.to_str().ok())
            else {
                return result(response).await;
            };
            address = location.to_string();
        }
        failed("Too many redirects")
    }
}

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        let tools = ServerCapabilities::builder().enable_tools().build();
        ServerConfig::new(tools)
            .with_server_info(Implementation::new("shlf.bid", "1.1.0"))
            .with_instructions(Texts::default().sized(INSTRUCTIONS))
    }
}

fn with_query(path: &str, parameters: &Value) -> String {
    let fields = parameters.as_object().into_iter().flatten();
    let given = fields.filter_map(|(name, value)| match value {
        Value::Null => None,
        Value::String(text) => Some(format!("{name}={}", segment(text))),
        other => Some(format!("{name}={other}")),
    });
    let query = given.collect::<Vec<_>>().join("&");
    let separator = if path.contains('?') { '&' } else { '?' };
    if query.is_empty() { path.to_string() } else { format!("{path}{separator}{query}") }
}

fn segment(text: &str) -> String {
    form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn failed(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

async fn result(response: Response) -> CallToolResult {
    let is_success = response.status().is_success();
    let body = to_bytes(response.into_body(), MAX_ANSWER).await.unwrap_or_default();
    let value: Value = serde_json::from_slice(&body).unwrap_or_default();
    match is_success {
        true => CallToolResult::structured(value),
        false => CallToolResult::error(vec![ContentBlock::text(value.to_string())]),
    }
}
