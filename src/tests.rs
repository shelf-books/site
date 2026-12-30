// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::data::recommend::{InLanguage, Reason, Source};
use crate::data::{NoEdits, Snapshot};
use crate::views::{Options, Sort};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/catalogue-2026-11-05");

struct Answer {
    status: u16,
    headers: axum::http::HeaderMap,
    text: String,
}

impl Answer {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default()
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.text).expect("json")
    }
}

fn crawl() -> Option<Arc<crate::data::Crawl>> {
    static CRAWL: std::sync::OnceLock<Arc<crate::data::Crawl>> =
        std::sync::OnceLock::new();
    let crawl = CRAWL.get_or_init(|| {
        let fact = |field: &str, value: &str| facts::Fact {
            field: field.into(),
            value: value.into(),
            detail: String::new(),
            sites: 1,
        };
        let row = facts::Row {
            site: "goodreads".into(),
            kind: facts::Kind::Book,
            id: "777".into(),
            url: "https://www.goodreads.com/book/show/777".into(),
            target: (facts::Kind::Book, 11),
            fetched: 1_765_000_000,
            facts: vec![
                fact("pages", "320"),
                fact("setting", "Harbour Lane"),
                fact("first_published", "1998"),
                fact("original_title", "Harry Potter"),
                facts::Fact {
                    detail: "won 1990".into(),
                    ..fact("award", "Series Prize")
                },
                facts::Fact { detail: "won 2001".into(), ..fact("award", "Later Prize") },
            ],
        };
        let directory =
            std::env::temp_dir().join(format!("site-crawl-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("directory");
        std::fs::write(directory.join("facts.bin.000"), facts::write(&[row]))
            .expect("crawl");
        let suspects = concat!(
            r#"{"kind":"book","id":11,"check":"award_before_publication","detail":"a"}"#,
            "\n",
            r#"{"kind":"author","id":3,"check":"birth_dates","detail":"b"}"#,
            "\n",
        );
        std::fs::write(directory.join("suspects.jsonl"), suspects).expect("suspects");
        Arc::new(crate::data::open_crawl(&directory).expect("crawl fixture"))
    });
    Some(crawl.clone())
}

pub fn snapshot() -> Snapshot {
    let books = Arc::new(books::Books::open(Path::new(FIXTURE)).expect("fixture"));
    Snapshot::new(books, crawl(), Arc::new(NoEdits))
}

async fn send(request: axum::http::Request<axum::body::Body>) -> Answer {
    use tower::ServiceExt;
    crate::data::install(snapshot());
    let response = crate::api::router().oneshot(request).await.expect("answer");
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.expect("body");
    let text = String::from_utf8(bytes.to_vec()).expect("text");
    Answer { status: parts.status.as_u16(), headers: parts.headers, text }
}

async fn get(address: &str) -> Answer {
    send(axum::http::Request::get(address).body(axum::body::Body::empty()).unwrap()).await
}

async fn ids(address: &str) -> Vec<u64> {
    let answer = get(address).await.json();
    let results = answer["results"].as_array().cloned().unwrap_or_default();
    results.iter().filter_map(|book| book["id"].as_u64()).collect()
}

#[tokio::test]
async fn searches_find_titles_authors_and_misspellings() {
    let first = async |query: &str| {
        ids(&format!("/api/v1/search?q={query}")).await.first().copied()
    };
    for query in ["harry+potter", "philosopher", "PHILOSOPHER%27S+ston", "philosofers"] {
        assert_eq!(first(query).await, Some(10), "{query}");
    }
    assert_eq!(first("dune").await, Some(12));
    assert_eq!(first("dun").await, Some(12));
    assert_eq!(first("frank+herbert").await, Some(12));
    assert_eq!(first("stiftelsen").await, Some(13));
    assert_eq!(first("xyzzy").await, None);
}

#[tokio::test]
async fn invalid_parameters_are_named() {
    for (address, message) in [
        ("search?q=x&limit=0", "limit must be 1-250"),
        ("search?page=51", "page must be 1-50"),
        ("search?page=50&limit=250", "page * limit must be 1-2500"),
        ("search?cursor=-1", "cursor must be a number"),
        ("search?q=x&cursor=2490", "cursor + limit must be 1-2500"),
        ("search?language=xx", "language must be one of en, de, sv"),
        ("search?cover=maybe", "cover must be true or false"),
        ("search?year_from=x", "year_from must be a number"),
        ("search?year_from=2000&year_to=1990", "year_from must not be after year_to"),
        ("recommend?ids=10&limit=51", "limit must be 1-50"),
        ("suggest?q=x&limit=21", "limit must be 1-20"),
        ("authors?q=x&limit=251", "limit must be 1-250"),
        ("series?q=x&cursor=2490", "cursor + limit must be 1-2500"),
        ("works?ids=", "ids needs 1-100 values"),
        ("works/x", "work id must be a number"),
        ("works/99999999999", "work id must be at most 4294967295"),
        ("works?record=OL10W", "record must be like ol:OL893414W"),
        ("search?tag=nonsense", "tag nonsense does not exist, see /api/v1/tags"),
        ("search?tag=-nonsense", "tag -nonsense does not exist, see /api/v1/tags"),
        ("authors/100/works?sort=random", "sort=random is only for /api/v1/search"),
        ("changes", "since is required"),
        (
            "facts/suspects?check=nonsense",
            "check must be one of birth_dates, death_dates, died_before_born, \
                award_before_publication, original_title_is_series, shared_record, \
                broken_text",
        ),
        ("recommend?ids=1,2,3,4,5,6,7,8,9,10,11", "ids needs 1-10 values"),
        ("isbn/123", "not a valid ISBN"),
        ("isbn/123/cover", "not a valid ISBN"),
        ("isbn/9780747532699/cover?width=200", "width must be one of 160, 320, 640"),
        (
            "search?sort=bad",
            "sort must be one of popular, year, newest, title, rating, random",
        ),
    ] {
        let answer = get(&format!("/api/v1/{address}")).await;
        assert_eq!(answer.status, 400, "{address}");
        let error =
            serde_json::json!({ "code": "invalid_parameter", "message": message });
        assert_eq!(answer.json()["error"], error, "{address}");
    }
    for address in [
        "works/999",
        "works/999/editions",
        "works?record=ol:OL999W",
        "authors/999",
        "authors?record=ol:OL999A",
        "series/12345",
        "recommend?ids=999",
        "tags?slug=nonsense",
        "facts/author/999999999",
        "facts/works/11",
        "nix",
        "random",
        "facts/find?site=goodreads&id=777",
        "tags/fantasy",
        "isbn/9780747532699/check",
        "isbn/9780306406157",
        "isbn/9780306406157/cover",
    ] {
        let answer = get(&format!("/api/v1/{address}")).await;
        assert_eq!(answer.status, 404, "{address}");
        assert_eq!(answer.json()["error"]["code"], "not_found", "{address}");
    }
}

#[tokio::test]
async fn books_are_merged_across_languages() {
    let book = get("/api/v1/works/10?language=de").await.json();
    assert_eq!(book["title"], "Harry Potter und der Stein der Weisen");
    assert_eq!(book["languages"].as_array().unwrap().len(), 3);
    let series = serde_json::json!({ "id": 10, "name": "Harry-Potter-Reihe", "position": 1, "next": 11 });
    assert_eq!(book["series"], series);
    let english = get("/api/v1/works/10").await.json();
    assert_eq!(english["isbns"], serde_json::json!(["9780747532699"]));
    assert_eq!(english["stats"]["readers"], 12_345);
    let positions = get("/api/v1/series/10").await.json()["works"]
        .as_array()
        .unwrap()
        .iter()
        .map(|volume| volume["position"].clone())
        .collect::<Vec<_>>();
    assert_eq!(positions, [1, 2, 3]);
    assert!(!ids("/api/v1/recommend?ids=12&language=en").await.contains(&12));
    assert!(!ids("/api/v1/recommend?ids=12").await.contains(&12));
}

#[tokio::test]
async fn books_name_the_bookstores_of_their_language() {
    let stores = |book: &serde_json::Value| {
        let offers = book["buy"].as_array().expect("offers").iter();
        offers.map(|offer| offer["url"].to_string()).collect::<Vec<_>>().join(" ")
    };
    let english = get("/api/v1/works/10").await.json();
    assert!(stores(&english).contains("waterstones.com/books/search/term/9780747532699"));
    assert!(!stores(&english).contains("thalia.de"));
}

#[tokio::test]
async fn addresses_are_unique_and_moved_ids_redirect() {
    for (address, target) in [
        ("/api/v1/works/5?language=de", "/api/v1/works/10?language=de"),
        ("/api/v1/works/5/editions?limit=1", "/api/v1/works/10/editions?limit=1"),
        ("/api/v1/search/?q=dune", "/api/v1/search?q=dune"),
        ("/api/v1/works/010?utm=x", "/api/v1/works/10?utm=x"),
    ] {
        let answer = get(address).await;
        assert_eq!(
            (answer.status, answer.header("location")),
            (301, target),
            "{address}"
        );
    }
}

#[tokio::test]
async fn unknown_parameters_are_ignored() {
    for unused in ["utm=x&p=0", "sort=bogus", "limit=0", "year_from=x", "cover=maybe"] {
        let answer = get(&format!("/api/v1/works/10?{unused}")).await;
        assert_eq!(answer.status, 200, "{unused}");
        assert_eq!(answer.json(), get("/api/v1/works/10").await.json(), "{unused}");
    }
}

#[tokio::test]
async fn answers_can_be_cut_to_the_wanted_fields() {
    use serde_json::json;
    let answer = get("/api/v1/works/10?fields=title,series.name,nothing").await;
    let series = json!({ "name": "Harry Potter" });
    let title = "Harry Potter and the Philosopher's Stone";
    assert_eq!(answer.json(), json!({ "title": title, "series": series }));
    assert_eq!(answer.header("cache-tag"), "api,w10");
    assert_ne!(answer.header("etag"), get("/api/v1/works/10").await.header("etag"));
    let found = get("/api/v1/search?q=dune&limit=1&fields=id").await.json();
    assert_eq!(found["results"], json!([{ "id": 12 }]));
    assert!(found["more"].is_boolean(), "{found}");
    let known = get("/api/v1/isbn/9780747532699?fields=book.title").await.json();
    assert_eq!(known, json!({ "book": { "title": title } }));
    assert_eq!(get("/api/v1/works/12?fields=series.name").await.text, "{}");
    for address in [
        "isbn/9780747532699?fields=title",
        "suggest?q=dune&fields=title",
        "languages?fields=code",
        "search?q=dune&fields=results.title",
    ] {
        let answer = get(&format!("/api/v1/{address}")).await;
        assert_eq!(answer.status, 400, "{address}");
        assert_eq!(answer.header("cache-control"), "", "{address}");
    }
    for address in [
        "suggest?q=dune&fields=label",
        "languages?fields=language",
        "tags?fields=slug",
        "works/10?fields=nothing,title",
    ] {
        assert_eq!(get(&format!("/api/v1/{address}")).await.status, 200, "{address}");
    }
    assert_eq!(get("/suggest?q=dune&fields=label").await.status, 200);
    let random = get("/api/v1/search?sort=random&limit=1&fields=id").await;
    assert_eq!(random.header("cache-control"), "no-store");
    assert_eq!(random.json()["results"][0].as_object().unwrap().len(), 1);
    let missing = get("/api/v1/works/999?fields=id").await.json();
    assert_eq!(missing["error"]["code"], "not_found");
}

#[tokio::test]
async fn the_api_description_is_purged_with_the_pages() {
    let answer = get("/openapi.json").await;
    assert_eq!(answer.header("cache-tag"), "shlf-catalogue");
}

#[tokio::test]
async fn answers_are_cached_and_tagged_until_the_data_changes() {
    let answer = get("/api/v1/works/10").await;
    let version = answer.header("etag").to_string();
    assert!(answer.header("cache-control").contains("s-maxage=3600"));
    assert_eq!(answer.header("cache-tag"), "api,w10");
    assert_eq!(get("/api/v1/authors/100").await.header("cache-tag"), "api,a100");
    for known in [version.clone(), format!("\"x\", {version}")] {
        let request =
            axum::http::Request::get("/api/v1/works/10").header("if-none-match", known);
        let answer = send(request.body(axum::body::Body::empty()).unwrap()).await;
        assert_eq!((answer.status, answer.text.len()), (304, 0));
    }
    let random = get("/api/v1/search?sort=random").await;
    assert_eq!((random.header("cache-control"), random.header("etag")), ("no-store", ""));
    assert_eq!(get("/api/v1/works/999").await.header("cache-control"), "");
}

fn mismatch(spec: &Value, schema: &Value, value: &Value, path: &str) -> Option<String> {
    let mut schemas = vec![schema];
    let mut index = 0;
    while let Some(&schema) = schemas.get(index) {
        if let Some(name) = schema["$ref"].as_str() {
            schemas.push(spec.pointer(name.trim_start_matches('#')).unwrap());
        }
        schemas.extend(schema["allOf"].as_array().into_iter().flatten());
        index += 1;
    }
    let fits = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        _ => false,
    };
    for schema in &schemas {
        if schema["type"].as_str().is_some_and(|kind| !fits(kind)) {
            return Some(format!("{path} is not {}", schema["type"]));
        }
        if schema["enum"].as_array().is_some_and(|known| !known.contains(value)) {
            return Some(format!("{path} has an unknown value"));
        }
        let required = schema["required"].as_array().into_iter().flatten();
        let mut missing =
            required.filter(|name| value.get(name.as_str().unwrap()).is_none());
        if let Some(name) = missing.next() {
            return Some(format!("{path} lacks {name}"));
        }
    }
    if let Some(items) = value.as_array() {
        let schema = schemas.iter().find(|schema| schema["items"].is_object())?;
        let mut found = items.iter().zip(0..);
        return found.find_map(|(item, index)| {
            mismatch(spec, &schema["items"], item, &format!("{path}[{index}]"))
        });
    }
    let mut fields = value.as_object()?.iter();
    fields.find_map(|(name, value)| {
        let mut known =
            schemas.iter().filter_map(|schema| schema["properties"].get(name));
        let path = format!("{path}.{name}");
        match known.next() {
            Some(schema) => mismatch(spec, schema, value, &path),
            None => Some(format!("{path} is not documented")),
        }
    })
}

#[tokio::test]
async fn answers_match_the_published_specification() {
    let spec: Value = serde_json::from_str(crate::api::OPENAPI).unwrap();
    let mut documented: Vec<&String> =
        spec["paths"].as_object().unwrap().keys().collect();
    documented.retain(|path| {
        path.starts_with("/api/")
            && spec["paths"][path]["get"]["responses"]["200"].is_object()
    });
    for (path, address) in [
        ("/api/v1/search", "search?q=harry"),
        ("/api/v1/search", "search?tag=fantasy&limit=1"),
        ("/api/v1/suggest", "suggest?q=ha"),
        ("/api/v1/suggest", "suggest?q=rowling"),
        ("/api/v1/works", "works?ids=10,2000010,999"),
        ("/api/v1/works/{id}", "works/10"),
        ("/api/v1/works/{id}", "works/10?language=de"),
        ("/api/v1/works/{id}", "works/13?language=sv"),
        ("/api/v1/works", "works?record=ol:OL10W"),
        ("/api/v1/works", "works?record=goodreads:777"),
        ("/api/v1/works/{id}/editions", "works/10/editions?limit=1"),
        ("/api/v1/recommend", "recommend?ids=10,12"),
        ("/api/v1/recommend", "recommend?ids=12"),
        ("/api/v1/search", "search?sort=random&tag=fantasy&language=de"),
        ("/api/v1/search", "search?language=de&limit=1&sort=year"),
        ("/api/v1/authors", "authors?q=rowling&limit=1"),
        ("/api/v1/authors", "authors?ids=100,999,x"),
        ("/api/v1/authors", "authors?record=ol:OL100A"),
        ("/api/v1/authors/{id}", "authors/100?language=de"),
        ("/api/v1/authors/{id}", "authors/102"),
        ("/api/v1/authors/{id}/works", "authors/100/works?limit=1"),
        ("/api/v1/series", "series?q=harry"),
        ("/api/v1/series/{id}", "series/11?language=de"),
        ("/api/v1/isbn", "isbn?isbns=9780747532699,9780306406157,abc"),
        ("/api/v1/isbn/{isbn}", "isbn/0747532699"),
        ("/api/v1/languages", "languages"),
        ("/api/v1/tags", "tags?language=sv"),
        ("/api/v1/tags", "tags?slug=fantasy"),
        ("/api/v1/changes", "changes?since=0"),
        ("/api/v1/facts/{kind}/{id}", "facts/work/11"),
        ("/api/v1/facts/{kind}/{id}", "facts/work/11?site=hardcover"),
        ("/api/v1/facts", "facts?site=goodreads&kind=work&id=777"),
        ("/api/v1/facts", "facts?site=goodreads&id=777"),
        ("/api/v1/facts/suspects", "facts/suspects?limit=1"),
    ] {
        let answer = get(&format!("/api/v1/{address}")).await;
        assert_eq!(answer.status, 200, "{address}");
        let content = &spec["paths"][path]["get"]["responses"]["200"]["content"];
        let content = &content["application/json"];
        assert_eq!(mismatch(&spec, &content["schema"], &answer.json(), address), None);
        documented.retain(|known| *known != path);
    }
    assert_eq!(documented, Vec::<&String>::new(), "untested endpoints");
}

#[tokio::test]
async fn edits_are_compacted_only_when_the_catalogue_itself_shows_them() {
    use crate::edits::{Edit, Edits, Overlay, Settings};
    let directory =
        std::env::temp_dir().join(format!("site-edits-{}", std::process::id()));
    let settings = Settings { directory: directory.clone(), export: None };
    let edits = Edits::open(settings).expect("edits");
    let title = |value: &str| Edit {
        kind: "work".into(),
        id: 10,
        field: "title".into(),
        value: value.into(),
        language: "en".into(),
        ..Edit::default()
    };
    let overlay = Overlay::of([title("A Better Title")].into_iter());
    let books = Arc::new(books::Books::open(Path::new(FIXTURE)).expect("fixture"));
    use crate::catalogue::{name, shows_unedited, target};
    let data = Snapshot::new(books, None, Arc::new(overlay));
    let found = target(&data, &edits, "work", 10).expect("work 10");
    assert_eq!(name(&data, &edits, &found, "en"), "A Better Title");
    assert!(!shows_unedited(&data, &edits, &title("A Better Title")));
    let original = name(&data.unedited(), &edits, &found, "en");
    assert!(shows_unedited(&data, &edits, &title(&original)));
    std::fs::remove_dir_all(directory).ok();
}

#[tokio::test]
async fn an_edit_changes_the_version_of_its_own_page_only() {
    use crate::edits::{Edit, Overlay, WORK};
    use tower::ServiceExt;
    let edit = Edit {
        kind: WORK.into(),
        id: 10,
        field: "title".into(),
        value: "A Better Title".into(),
        language: "en".into(),
        ..Edit::default()
    };
    let version = async |data: &Arc<Snapshot>, id: u32| {
        let router = axum::Router::new()
            .route("/{id}", axum::routing::get(
                async |axum::Extension(data): axum::Extension<Arc<Snapshot>>,
                       axum::extract::Path(id): axum::extract::Path<u32>| {
                    axum::Json(data.work(id, Options::default()).expect("work"))
                },
            ))
            .layer(axum::Extension(data.clone()));
        let request = axum::http::Request::get(format!("/{id}"));
        let request = request.body(axum::body::Body::empty()).unwrap();
        let answer = router.oneshot(request).await.unwrap();
        crate::api::versioned(None, answer).await.headers()["etag"].clone()
    };
    let plain = Arc::new(snapshot());
    let edits = Arc::new(Overlay::of([edit].into_iter()));
    let edited = Arc::new(Snapshot::new(plain.books.clone(), crawl(), edits));
    assert_ne!(version(&plain, 10).await, version(&edited, 10).await);
    assert_eq!(version(&plain, 12).await, version(&edited, 12).await);
}

#[test]
fn reader_edits_reach_search_isbn_and_series() {
    use crate::edits::{EDITION, Edit, NEW, Overlay, SERIES, WORK};
    use crate::views::ADDED;
    let books = Arc::new(books::Books::open(Path::new(FIXTURE)).expect("fixture"));
    let plain = Snapshot::new(books.clone(), None, Arc::new(NoEdits));
    let shown = |id| books.shown(books.group(id).expect("work"), None);
    let name =
        plain.series_of(books.edition(shown(10))).expect("series").name.to_string();
    let edit = |kind: &str, id: u32, field: &str, value: &str| Edit {
        kind: kind.into(),
        id,
        field: field.into(),
        value: value.into(),
        ..Edit::default()
    };
    let edits = [
        edit(NEW, 1001, "title", "The Lantern Keeper"),
        edit(NEW, 1001, "author", "Olaf Dahl"),
        edit(NEW, 1001, "language", "en"),
        edit(NEW, 1001, "isbn", "9780000000019"),
        Edit {
            edition: "9780000000026".into(),
            ..edit(EDITION, 12, "format", "paperback")
        },
        Edit { detail: "7".into(), ..edit(WORK, 12, SERIES, &name) },
        Edit { old: name.clone(), ..edit(WORK, 11, SERIES, "") },
    ];
    let data =
        Snapshot::new(books.clone(), None, Arc::new(Overlay::of(edits.into_iter())));
    let options = Options::default();

    let found = data.search("lantern", options).expect("search").results;
    assert_eq!(found.first().map(|book| book.id), Some(ADDED + 1001));
    let suggested = data.suggest("olaf da", options).expect("suggest");
    assert!(suggested.iter().any(|suggestion| suggestion.id == ADDED + 1001));
    assert_eq!(
        data.isbn("9780000000019").map(|found| found.book.id).ok(),
        Some(ADDED + 1001)
    );
    assert_eq!(data.isbn("9780000000026").map(|found| found.book.id).ok(), Some(12));

    let id = ADDED + 1001;
    assert!(i32::try_from(id).is_ok(), "Shelf 1.9 reads ids as Int");
    let work = data.work(id, options).expect("added work");
    assert_eq!((work.book.id, work.isbns.len(), work.editions.len()), (id, 1, 1));
    let german = Options { language: Some("de"), ..options };
    assert!(data.work(id, german).is_err());
    assert!(data.work(ADDED + 1002, options).is_err());
    let editions = data.work_editions(id, options).expect("editions").results;
    assert_eq!(editions, work.editions);
    let wanted = [id.to_string(), (ADDED + 1002).to_string()];
    let batch = data.works(&[&wanted[0], &wanted[1]], options).expect("works");
    assert_eq!((batch.results[0].id, batch.missing), (id, vec![ADDED + 1002]));
    assert!(data.recommend(&[id], options).expect("no similar books").is_empty());

    let series = data.series_of(books.edition(shown(10))).expect("series");
    let ids: Vec<u32> =
        series.volumes.iter().map(|&(_, number)| data.book(number).id).collect();
    assert!(ids.contains(&12) && !ids.contains(&11), "{ids:?}");
    assert!(data.series_of(books.edition(shown(11))).is_none());
    assert_eq!(
        data.series_of(books.edition(shown(12))).map(|series| series.position),
        Some(7)
    );
}

#[test]
fn an_isbn_finds_only_its_book() {
    let data = snapshot();
    let number = (0..data.books.editions().len() as u32)
        .find(|&number| !data.books.details(number).isbns.is_empty())
        .expect("a book with an ISBN");
    let isbn = books::isbn::isbn13(data.books.details(number).isbns[0]);
    let wanted = data.isbn(&isbn).expect("book").book.id;
    let hyphenated = format!("{}-{}-{}", &isbn[..3], &isbn[3..12], &isbn[12..]);
    let ids = |query: &str, options| -> Vec<u32> {
        let found = data.search(query, options).expect("search").results;
        found.iter().map(|book| book.id).collect()
    };
    let by_title = Options { sort: Some(Sort::Title), ..Options::default() };
    assert_eq!(ids(&isbn, Options::default()), [wanted]);
    assert_eq!(ids(&hyphenated, by_title), [wanted]);
    let before_print = Options { year_to: Some(1), ..Options::default() };
    assert!(ids(&isbn, before_print).is_empty());
    assert!(ids("978-9-999-99999-1", Options::default()).is_empty());
}

#[test]
fn year_filters_follow_edited_years() {
    use crate::edits::{Edit, Overlay, WORK};
    let books = Arc::new(books::Books::open(Path::new(FIXTURE)).expect("fixture"));
    let edit = Edit {
        kind: WORK.into(),
        id: 10,
        field: "first_published".into(),
        value: "1723".into(),
        ..Edit::default()
    };
    let edits = Arc::new(Overlay::of([edit].into_iter()));
    let data = Snapshot::new(books.clone(), None, edits);
    let number = books.shown(books.group(10).expect("work"), None);
    let edition = books.edition(number);
    let language = books.code(edition.language);
    let listed = |year: u16| {
        let year = Some(u32::from(year));
        let language = Some(language);
        let options =
            Options { language, year_from: year, year_to: year, ..Options::default() };
        let page = data.search("", options).expect("catalogue");
        assert_eq!(page.total, Some(page.results.len()));
        page.results.iter().any(|book| book.id == 10)
    };
    assert!(edition.year > 0 && listed(1723) && !listed(edition.year));
}

#[test]
fn tags_combine_and_exclude() {
    let data = snapshot();
    let ids = |tag: &str| -> Vec<u32> {
        let options =
            Options { tag: Some(tag), language: Some("en"), ..Options::default() };
        let page = data.search("", options).expect("catalogue");
        assert_eq!(page.total, Some(page.results.len()));
        let ids: Vec<u32> = page.results.iter().map(|book| book.id).collect();
        let searched = data.search("harry potter", options).expect("search").results;
        let named = page.results.iter().filter(|book| book.title.contains("Harry"));
        assert_eq!(searched.len(), named.count(), "{tag}");
        ids
    };
    let all = ids("");
    let tags = data.tags(Options::default()).expect("tags");
    let (first, second) = tags
        .iter()
        .flat_map(|one| tags.iter().map(move |two| (&*one.slug, &*two.slug)))
        .find(|(one, two)| {
            let (one, two) = (ids(one), ids(two));
            one.iter().any(|id| two.contains(id))
                && one.iter().any(|id| !two.contains(id))
        })
        .expect("tags that overlap");
    let (with_first, with_second) = (ids(first), ids(second));
    let picked = |accepts: &dyn Fn(&u32) -> bool| -> Vec<u32> {
        all.iter().copied().filter(accepts).collect()
    };
    let has = |list: &[u32], id: &u32| list.contains(id);
    assert_eq!(
        ids(&format!("{first}, {second}")),
        picked(&|id| has(&with_first, id) && has(&with_second, id))
    );
    assert_eq!(
        ids(&format!("{first},-{second}")),
        picked(&|id| has(&with_first, id) && !has(&with_second, id))
    );
    assert_eq!(ids(&format!("-{second}")), picked(&|id| !has(&with_second, id)));
    for unknown in ["-no-such-tag", &format!("{first},no-such-tag")] {
        let options = Options { tag: Some(unknown), ..Options::default() };
        assert_eq!(data.search("", options).err().map(|error| error.status), Some(400));
    }
    let many = "a,".repeat(51);
    let many = Options { tag: Some(&many), ..Options::default() };
    assert_eq!(data.search("harry", many).err().map(|error| error.status), Some(400));
}

#[test]
fn edited_facts_and_editions_reach_the_work() {
    use crate::edits::{EDITION, Edit, Overlay, WORK};
    let books = Arc::new(books::Books::open(Path::new(FIXTURE)).expect("fixture"));
    let edit = |kind: &str, field: &str, value: &str| Edit {
        kind: kind.into(),
        id: 10,
        field: field.into(),
        value: value.into(),
        ..Edit::default()
    };
    let edits = [
        edit(WORK, "setting_place", "Harbour Lane"),
        edit(WORK, "original_language", "fr"),
        edit(WORK, "page_count", "313"),
        edit(WORK, "first_published", "1931"),
        Edit { detail: "illustrator".into(), ..edit(WORK, "contributor", "Ida Lund") },
        Edit { edition: "9780000000033".into(), ..edit(EDITION, "pages", "212") },
        Edit { edition: "9780000000033".into(), ..edit(EDITION, "narrator", "Per Holm") },
    ];
    let data = Snapshot::new(books, None, Arc::new(Overlay::of(edits.into_iter())));
    let work = data.work(10, Options::default()).expect("work 10");

    assert_eq!(work.settings, ["Harbour Lane"]);
    assert_eq!(work.original_language.as_deref(), Some("fr"));
    assert_eq!(work.pages, Some(313));
    assert_eq!(work.book.year, Some(1931), "lists and search show the edited year");
    assert!(work.contributors.iter().any(|known| known.name == "Ida Lund"));
    let isbn = Some("9780000000033".to_string());
    let edition =
        work.editions.iter().find(|edition| edition.isbn == isbn).expect("edition");
    assert_eq!(
        (edition.pages, edition.narrator.as_deref()),
        (Some(212), Some("Per Holm"))
    );
}

pub async fn call_tool(router: axum::Router, tool: &str, arguments: Value) -> Value {
    let parameters = serde_json::json!({ "name": tool, "arguments": arguments });
    ask_mcp(router, "tools/call", parameters).await
}

async fn ask_mcp(router: axum::Router, method: &str, parameters: Value) -> Value {
    use tower::ServiceExt;
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": parameters,
    });
    let request = axum::http::Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("host", "shlf.bid")
        .header("x-visitor-address", "198.51.100.7")
        .header("cf-ipcountry", "DE")
        .body(axum::body::Body::from(call.to_string()))
        .unwrap();
    let response = router.oneshot(request).await.expect("answer");
    let bytes =
        axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
    let text = String::from_utf8_lossy(&bytes);
    let answer: Value = serde_json::from_slice(&bytes).expect(&text);
    answer["result"].clone()
}

#[tokio::test]
async fn agents_search_books_over_mcp() {
    crate::data::install(snapshot());
    let directory = std::env::temp_dir().join(format!("site-mcp-{}", std::process::id()));
    let settings = crate::edits::Settings { directory: directory.clone(), export: None };
    let edits = crate::edits::Edits::open(settings).expect("edits");
    let router = axum::Router::new().route_service("/mcp", crate::mcp::service(edits));

    let query = serde_json::json!({ "query": "philosopher" });
    let found = call_tool(router.clone(), "search", query).await;
    let id = found["structuredContent"]["results"][0]["id"].as_u64().expect("a book");
    let book = call_tool(
        router.clone(),
        "get",
        serde_json::json!({ "kind": "book", "ids": [id.to_string()] }),
    )
    .await;
    assert_eq!(book["structuredContent"]["id"], id, "{book}");

    let similar = serde_json::json!({ "list": "similar", "ids": [10] });
    let listed = call_tool(router.clone(), "list_books", similar).await;
    assert!(listed["structuredContent"]["results"].is_array(), "{listed}");

    let wanted = serde_json::json!({ "kind": "work", "id": 11 });
    let facts = call_tool(router.clone(), "crawled_facts", wanted).await;
    assert_eq!(facts["structuredContent"]["records"][0]["site"], "goodreads", "{facts}");

    let wanted = serde_json::json!({ "kind": "author" });
    let suspects = call_tool(router.clone(), "list_suspects", wanted).await;
    assert_eq!(suspects["structuredContent"]["results"][0]["id"], 3, "{suspects}");

    let answer = ask_mcp(router, "tools/list", serde_json::json!({})).await;
    let tools = answer["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 10);
    for tool in tools {
        for hint in ["readOnlyHint", "destructiveHint", "idempotentHint", "openWorldHint"]
        {
            assert!(tool["annotations"][hint].is_boolean(), "{hint} of {}", tool["name"]);
        }
    }
    std::fs::remove_dir_all(directory).ok();
}

#[tokio::test]
async fn facts_are_listed_per_site_and_found_by_site_ids() {
    let facts = get("/api/v1/facts/work/11").await.json();
    assert_eq!(facts["records"][0]["site"], "goodreads");
    assert_eq!(facts["records"][0]["facts"][1]["value"], "Harbour Lane");
    let found = get("/api/v1/facts?site=goodreads&kind=work&id=777").await.json();
    assert_eq!(found["results"][0]["id"], 11, "{found}");
    assert_eq!(found["results"][0]["records"][0]["kind"], "work");
    let any_kind = get("/api/v1/facts?site=goodreads&id=777").await.json();
    assert_eq!(any_kind, found);
    let missing = get("/api/v1/facts?site=goodreads&kind=work").await;
    assert_eq!(missing.status, 400);
    assert_eq!(missing.json()["error"]["message"], "id is required");
    assert_eq!(get("/api/v1/facts/book/10").await.status, 404);
}

#[tokio::test]
async fn suspects_are_filtered_and_paged() {
    let first = get("/api/v1/facts/suspects?limit=1").await.json();
    assert_eq!(first["results"][0]["kind"], "work");
    assert_eq!((&first["total"], &first["next"]), (&2.into(), &"1".into()));
    let last = get("/api/v1/facts/suspects?limit=1&cursor=1").await.json();
    assert_eq!((&last["results"][0]["id"], &last["next"]), (&3.into(), &Value::Null));
    let dates = get("/api/v1/facts/suspects?check=birth_dates&kind=author").await.json();
    assert_eq!(
        (&dates["total"], &dates["checks"]["birth_dates"]),
        (&1.into(), &1.into())
    );
    assert_eq!(get("/api/v1/facts/suspects?kind=shop").await.status, 400);
}

#[tokio::test]
async fn one_bad_id_leaves_the_other_books_found() {
    let found = get("/api/v1/works?ids=10,abc").await.json();
    assert_eq!(found["results"][0]["id"], 10, "{found}");
    assert_eq!(found["invalid"], serde_json::json!(["abc"]));
}

#[tokio::test]
async fn series_facts_stay_off_a_single_volume() {
    let work = get("/api/v1/works/11").await.json();
    let awards: Vec<&str> = work["awards"]
        .as_array()
        .expect("awards")
        .iter()
        .filter_map(|award| award["name"].as_str())
        .collect();
    assert_eq!(awards, ["Later Prize"], "an award before the book is the series'");
    assert_eq!(work["original_title"], Value::Null, "the series name is no title");
}

#[tokio::test]
async fn search_follows_the_asked_sort() {
    let titles = |answer: Value| -> Vec<String> {
        let results = answer["results"].as_array().expect("results").iter();
        let titles = results.filter_map(|book| book["title"].as_str());
        titles.map(str::to_lowercase).collect()
    };
    let found = titles(get("/api/v1/search?q=harry&limit=50").await.json());
    let sorted = titles(get("/api/v1/search?q=harry&sort=title&limit=50").await.json());
    assert!(sorted.len() > 1 && sorted.is_sorted(), "{sorted:?}");
    assert!(!found.is_sorted(), "relevance order differs, so the sort was applied");
}

#[test]
fn similar_books_share_the_tags_they_are_suggested_for() {
    let data = snapshot();
    let mut checked = 0;
    for number in 0..data.books.editions().len() as u32 {
        let language = data.books.edition(number).language;
        let source = InLanguage { snapshot: &data, language };
        let all = source.tags();
        let has = |id: u32, slug: &String| {
            source.tags_of(id).iter().any(|&tag| all[tag as usize].0 == slug)
        };
        for found in data.similar(number, 10) {
            let Reason::Alike { to, tags } = found.reason else { panic!("{found:?}") };
            assert!(found.id != to && !tags.is_empty(), "{to} {tags:?}");
            assert!(tags.iter().all(|slug| has(found.id, slug) && has(to, slug)));
            checked += 1;
        }
    }
    assert!(checked > 0, "the fixture has similar books");
}

#[tokio::test]
async fn shelf_1_9_keeps_working() {
    let similar = ids("/api/v1/similar/12?language=en&limit=5").await;
    assert_eq!(similar, ids("/api/v1/recommend?ids=12&language=en&limit=5").await);
    let listed = ids("/api/v1/catalogue/en?sort=newest&limit=3&cursor=0").await;
    assert_eq!(listed, ids("/api/v1/search?language=en&sort=newest&limit=3").await);
    assert!(listed.len() == 3 && !similar.is_empty());

    let tags = get("/api/v1/tags?language=en").await.json();
    let (tag, tag_of_shelf) = (&tags["results"][0], &tags["tags"][0]);
    assert_eq!(tag["work_count"], tag_of_shelf["works"]);
    for field in ["slug", "label", "category"] {
        assert!(tag[field].is_string() && tag[field] == tag_of_shelf[field], "{field}");
    }

    let work = get("/api/v1/works/10").await.json();
    assert!(!work["editions"].as_array().expect("editions").is_empty());
    let volumes = get("/api/v1/series/10").await.json();
    assert!(volumes["works"][0]["position"].is_u64());
}

#[tokio::test]
async fn whole_languages_are_walked_and_counted() {
    let total = get("/api/v1/search?language=en").await.json()["total"].clone();
    let (mut found, mut cursor) = (Vec::new(), "0".to_string());
    loop {
        let address = format!("/api/v1/search?language=en&limit=2&cursor={cursor}");
        let page = get(&address).await.json();
        assert_eq!(page["total"], total);
        let books = page["results"].as_array().expect("results").iter();
        found.extend(books.map(|book| book["id"].clone()));
        let Some(next) = page["next"].as_str() else { break };
        cursor = next.to_string();
    }
    assert_eq!(total, found.len());
    let beyond = get("/api/v1/search?language=en&cursor=3000000").await;
    assert_eq!((beyond.status, &beyond.json()["more"]), (200, &false.into()));
    let sorted = get("/api/v1/search?language=en&sort=title&cursor=3000000").await;
    assert_eq!(sorted.status, 400);
}

#[tokio::test]
async fn names_are_paged() {
    let first = get("/api/v1/series?q=a&limit=1").await.json();
    let next = first["next"].as_str().expect("another page");
    let second = get(&format!("/api/v1/series?q=a&limit=1&cursor={next}")).await.json();
    assert_ne!(first["results"][0]["id"], second["results"][0]["id"]);
}

#[tokio::test]
async fn records_of_other_sites_find_their_entry() {
    assert_eq!(ids("/api/v1/works?record=ol:OL5W").await, [10], "a merged work");
    assert_eq!(ids("/api/v1/works?record=goodreads:777").await, [11]);
    assert_eq!(ids("/api/v1/authors?record=ol:OL100A").await, [100]);
    assert_eq!(get("/api/v1/works?record=ol:OL100A").await.status, 404);
}

#[tokio::test]
async fn isbns_are_checked_and_converted() {
    let found = get("/api/v1/isbn?isbns=0-306-40615-2,0747532699,123").await.json();
    let forms = serde_json::json!({ "isbn": "9780306406157", "isbn10": "0306406152" });
    assert_eq!(found["missing"], serde_json::json!([forms]));
    assert_eq!(found["invalid"], serde_json::json!(["123"]));
    let known = &found["results"][0];
    assert_eq!(
        (&known["isbn"], &known["isbn10"]),
        (&"9780747532699".into(), &"0747532699".into())
    );
}

#[tokio::test]
async fn an_isbn_leads_to_the_cover_of_its_book() {
    let book = get("/api/v1/isbn/9780747532699").await.json()["book"].clone();
    let (id, language) = (&book["id"], book["language"].as_str().expect("language"));
    for (address, width) in
        [("9780747532699/cover", 320), ("0-7475-3269-9/cover?width=640", 640)]
    {
        let answer = get(&format!("/api/v1/isbn/{address}")).await;
        assert_eq!(answer.status, 307, "{address}");
        let wanted = format!("/book/{id}/{language}/{width}.avif");
        assert_eq!(answer.headers["location"], wanted.as_str());
    }
}

#[tokio::test]
async fn suggestions_end_at_the_limit() {
    for limit in 1..4 {
        let answer = get(&format!("/api/v1/suggest?q=h&limit={limit}")).await.json();
        assert_eq!(answer["results"].as_array().expect("results").len(), limit);
    }
}

#[test]
fn accepted_and_undone_edits_are_changes() {
    use crate::edits::{EDITION, Edit, Edits, NEW, Settings, WORK, undo};
    use crate::views::ADDED;
    let directory =
        std::env::temp_dir().join(format!("site-changes-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("directory");
    let edit = |kind: &str, id: u32| Edit {
        kind: kind.into(),
        id,
        field: "title".into(),
        value: "A Better Title".into(),
        ..Edit::default()
    };
    let line = |added: u32, batch: &str, edit: Edit| {
        let edits = [edit];
        serde_json::json!({
            "type": "publish", "added": added, "batch": batch, "editor": "a", "edits": edits,
        })
        .to_string()
            + "\n"
    };
    let log = line(100, "one", edit(WORK, 12))
        + &line(200, "two", edit(EDITION, 10))
        + &line(300, "three", edit(NEW, 1001));
    std::fs::write(directory.join("edits.log.jsonl"), log).expect("log");
    let changed = |since: u64| -> Vec<u32> {
        let settings = Settings { directory: directory.clone(), export: None };
        let edits = Edits::open(settings).expect("edits");
        let data = Snapshot::new(snapshot().books, None, edits.overlay());
        let changes = data.changes(since, Options::default()).expect("changes");
        assert_eq!(changes.catalogue, data.books.release);
        changes.page.results.iter().map(|change| change.id).collect()
    };
    assert_eq!(changed(0), [12, 10, ADDED + 1001]);
    assert_eq!(changed(200), [10, ADDED + 1001]);
    undo(&directory, "one").expect("undo");
    assert_eq!(changed(200), [10, ADDED + 1001, 12], "undoing is a change");
    std::fs::remove_dir_all(directory).ok();
}

#[tokio::test]
async fn sorted_searches_are_counted() {
    let sorted = get("/api/v1/search?q=harry+potter&sort=year&limit=1").await.json();
    let all = ids("/api/v1/search?q=harry+potter&sort=year&limit=250").await;
    assert_eq!(sorted["total"], all.len());
    assert!(!all.is_empty());
}
