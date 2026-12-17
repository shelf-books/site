use crate::data::{self, Snapshot};
use crate::edits::Edits;
use crate::views::{Answer, Error, Options};
use axum::{body::to_bytes, response::Response};
use base64::{Engine, engine::general_purpose::STANDARD};
use books::isbn::{isbn_key, isbn13};
use http::request::Parts;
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

const INSTRUCTIONS: &str = "The Shelf book catalogue: 6 million books and 2.5 million \
    authors in 33 languages, with series in reading order, ISBNs, covers and similar books. \
    Find ids with the search tools, then ask for the book, author or series. Pages and \
    images live at https://shlf.bid; answers name their own paths. Anyone may improve the \
    catalogue: read a page with get_page, then send changes with suggest_edits, with a \
    source for each. They wait for review and show on the pages once taken.";
const MAX_ANSWER: usize = 1 << 20;
const MAX_PAGE: u32 = 50;

#[derive(Clone)]
pub struct Tools {
    edits: Arc<Edits>,
}

#[derive(Deserialize, JsonSchema)]
struct Page {
    #[schemars(description = "work, author, series or new")]
    kind: String,
    #[schemars(description = "Id of the book, author or series")]
    id: u32,
    #[schemars(
        description = "Language code of the page, like 'en'; its first if left out"
    )]
    language: Option<String>,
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
struct Image {
    #[schemars(description = "JPEG, PNG, WebP or GIF file as base64, up to 8 MB")]
    base64: String,
}

#[derive(Deserialize, JsonSchema)]
struct Search {
    #[schemars(
        description = "Title, author, series or ISBN, for example 'dune herbert'"
    )]
    query: String,
    #[schemars(
        description = "Catalogue language code like 'en' or 'de'; all if left out"
    )]
    language: Option<String>,
    #[schemars(description = "Page of 20 results, from 1 to 50")]
    page: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct Names {
    #[schemars(description = "Name or part of it, for example 'le guin'")]
    query: String,
}

#[derive(Deserialize, JsonSchema)]
struct Id {
    #[schemars(description = "Id from a search answer")]
    id: u32,
    #[schemars(description = "Language code for titles and descriptions, like 'en'")]
    language: Option<String>,
    #[schemars(
        description = "Page of 20 books, from 1 to 50, where the answer is a list"
    )]
    page: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
struct Isbn {
    #[schemars(description = "ISBN-10 or ISBN-13, with or without dashes")]
    isbn: String,
}

pub fn service(edits: Arc<Edits>) -> StreamableHttpService<Tools, NeverSessionManager> {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();
    let tools = move || Ok(Tools { edits: edits.clone() });
    StreamableHttpService::new(tools, NeverSessionManager::default().into(), config)
}

#[tool_router]
impl Tools {
    #[tool(
        description = "Search books by title, author, series or ISBN. Answers ids, titles, \
            authors, years, languages and how many read them",
        annotations(title = "Search books", read_only_hint = true)
    )]
    fn search_books(&self, Parameters(search): Parameters<Search>) -> CallToolResult {
        answer(|data| {
            let language = search.language.as_deref();
            let options =
                Options { language, page: page(search.page)?, ..Options::default() };
            data.search(&search.query, options)
        })
    }

    #[tool(
        description = "Everything about a book: authors, description, series, subjects, \
            awards, settings, characters, editions with ISBNs and publishers, and links",
        annotations(title = "Get a book", read_only_hint = true)
    )]
    fn get_book(&self, Parameters(wanted): Parameters<Id>) -> CallToolResult {
        answer(|data| {
            let id = data.current_work(wanted.id).unwrap_or(wanted.id);
            data.work(id, language(&wanted))
        })
    }

    #[tool(
        description = "Books readers of a book also like",
        annotations(title = "Similar books", read_only_hint = true)
    )]
    fn similar_books(&self, Parameters(wanted): Parameters<Id>) -> CallToolResult {
        answer(|data| {
            let id = data.current_work(wanted.id).unwrap_or(wanted.id);
            Ok(json!({ "results": data.similar(id, language(&wanted))? }))
        })
    }

    #[tool(
        description = "The book with an ISBN",
        annotations(title = "Look up an ISBN", read_only_hint = true)
    )]
    fn lookup_isbn(&self, Parameters(wanted): Parameters<Isbn>) -> CallToolResult {
        answer(|data| {
            let book = data.isbn(&wanted.isbn)?;
            Ok(json!({ "isbn": isbn_key(&wanted.isbn).map(isbn13), "book": book }))
        })
    }

    #[tool(
        description = "Search authors by name",
        annotations(title = "Search authors", read_only_hint = true)
    )]
    fn search_authors(&self, Parameters(search): Parameters<Names>) -> CallToolResult {
        let found =
            |data: &Snapshot| data.search_authors(&search.query, Options::default());
        answer(|data| Ok(json!({ "results": found(data)? })))
    }

    #[tool(
        description = "Everything about an author: names, dates, places, biography, \
            awards, series and best known books",
        annotations(title = "Get an author", read_only_hint = true)
    )]
    fn get_author(&self, Parameters(wanted): Parameters<Id>) -> CallToolResult {
        answer(|data| {
            let id = data.current_author(wanted.id).unwrap_or(wanted.id);
            data.author(id, language(&wanted))
        })
    }

    #[tool(
        description = "All books of an author, 20 a page, most read first",
        annotations(title = "Books of an author", read_only_hint = true)
    )]
    fn author_books(&self, Parameters(wanted): Parameters<Id>) -> CallToolResult {
        answer(|data| {
            let id = data.current_author(wanted.id).unwrap_or(wanted.id);
            let options = Options { page: page(wanted.page)?, ..language(&wanted) };
            data.author_works(id, options)
        })
    }

    #[tool(
        description = "Search book series by name",
        annotations(title = "Search series", read_only_hint = true)
    )]
    fn search_series(&self, Parameters(search): Parameters<Names>) -> CallToolResult {
        let found =
            |data: &Snapshot| data.search_series(&search.query, Options::default());
        answer(|data| Ok(json!({ "results": found(data)? })))
    }

    #[tool(
        description = "A series with its books in reading order",
        annotations(title = "Get a series", read_only_hint = true)
    )]
    fn get_series(&self, Parameters(wanted): Parameters<Id>) -> CallToolResult {
        answer(|data| {
            let id = data.current_series(wanted.id).unwrap_or(wanted.id);
            data.series(id, language(&wanted))
        })
    }

    #[tool(
        description = "What a page shows now, field by field, with its editions: the \
            values suggest_edits changes",
        annotations(title = "Read a page for editing", read_only_hint = true)
    )]
    async fn get_page(&self, Parameters(page): Parameters<Page>) -> CallToolResult {
        let language = page.language.unwrap_or_default();
        result(self.edits.page(&page.kind, page.id, &language)).await
    }

    #[tool(
        description = "Suggest changes to books, authors, series, editions or new books. \
            Each needs a source address where possible. They are checked, wait for review \
            and show on the pages once taken. Limited per network and day",
        annotations(
            title = "Suggest edits",
            read_only_hint = false,
            destructive_hint = false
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
        description = "Upload a cover or author photo. Answers its name, to be sent as the \
            value of a cover or photo edit",
        annotations(
            title = "Upload an image",
            read_only_hint = false,
            destructive_hint = false
        )
    )]
    async fn upload_image(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(image): Parameters<Image>,
    ) -> CallToolResult {
        let Ok(bytes) = STANDARD.decode(image.base64.trim()) else {
            return CallToolResult::error(vec![ContentBlock::text(
                "This is not base64.",
            )]);
        };
        result(self.edits.upload(&parts.headers, bytes.into()).await).await
    }
}

#[tool_handler]
impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        let tools = ServerCapabilities::builder().enable_tools().build();
        ServerConfig::new(tools)
            .with_server_info(Implementation::new("shlf.bid", "1.0.0"))
            .with_instructions(INSTRUCTIONS)
    }
}

fn page(page: Option<u32>) -> Answer<Option<u32>> {
    match page.unwrap_or(1) {
        page @ 1..=MAX_PAGE => Ok(Some(page)),
        _ => Err(Error::invalid(format!("page must be 1-{MAX_PAGE}"))),
    }
}

fn language(wanted: &Id) -> Options<'_> {
    Options { language: wanted.language.as_deref(), ..Options::default() }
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

fn answer<T: Serialize>(
    find: impl FnOnce(&Arc<Snapshot>) -> Answer<T>,
) -> CallToolResult {
    let Some(data) = data::current() else {
        return CallToolResult::error(vec![ContentBlock::text("Catalogue is loading")]);
    };
    match find(&data) {
        Ok(found) => CallToolResult::structured(json!(found)),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error.message)]),
    }
}
