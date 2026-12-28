// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::{
    home::{current_year, first_volumes},
    *,
};
use crate::{
    data::Kind,
    edits::{NEW, SERIES, tag},
    views::{Book, CatalogueTag, IsbnMatch, Options, Sort},
};
use books::{POPULAR, isbn::isbn_key};

const RESULTS_PER_PAGE: u32 = 20;
const MAX_RESULTS_PAGE: usize = 11;
const FOUND_AUTHORS: u32 = 3;
const SERIES_AUTHORS: usize = 3;
const SUMMARY_TITLES: usize = 6;
const NEW_FIELDS: [(&str, &str); 7] = [
    ("series", "detail_series"),
    ("original_title", "detail_original_title"),
    ("translator", "detail_translated_by"),
    ("publisher", "detail_publisher"),
    ("page_count", "detail_pages"),
    ("isbn", "detail_isbn"),
    ("tag", "detail_genres"),
];

const NATIVE_NAMES: [(&str, &str); 33] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("es", "Español"),
    ("et", "Eesti"),
    ("sv", "Svenska"),
    ("pl", "Polski"),
    ("cs", "Čeština"),
    ("ko", "한국어"),
    ("fi", "Suomi"),
    ("ja", "日本語"),
    ("lv", "Latviešu"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("it", "Italiano"),
    ("te", "తెలుగు"),
    ("hi", "हिन्दी"),
    ("zh", "中文"),
    ("nl", "Nederlands"),
    ("da", "Dansk"),
    ("no", "Norsk"),
    ("hu", "Magyar"),
    ("ro", "Română"),
    ("tr", "Türkçe"),
    ("hr", "Hrvatski"),
    ("ca", "Català"),
    ("el", "Ελληνικά"),
    ("uk", "Українська"),
    ("bg", "Български"),
    ("sr", "Српски"),
    ("ar", "العربية"),
    ("he", "עברית"),
    ("lt", "Lietuvių"),
];

struct FoundAuthor {
    id: u32,
    name: String,
    detail: String,
    photo: String,
}

#[derive(Template)]
#[template(path = "results.html")]
struct Results {
    texts: Texts,
    query: String,
    encoded: String,
    authors: Vec<FoundAuthor>,
    rows: Vec<Row>,
    previous: Option<String>,
    next: Option<String>,
}

#[derive(Template)]
#[template(path = "list.html")]
struct List {
    texts: Texts,
    link: String,
    name: String,
    note: String,
    drawing: String,
    start: usize,
    tags: Vec<(String, Item)>,
    rows: Vec<Row>,
    previous: Option<String>,
    next: Option<String>,
}

#[derive(Template)]
#[template(path = "series.html")]
struct SeriesPage {
    texts: Texts,
    name: String,
    books: String,
    by: String,
    note: String,
    text: String,
    summary: String,
    authors: Vec<Item>,
    alternates: Vec<(String, String)>,
    link: String,
    data: String,
    rows: Vec<Row>,
    previous: Option<String>,
    next: Option<String>,
}

#[derive(Template)]
#[template(path = "new.html")]
struct NewPage {
    texts: Texts,
    id: u32,
    title: String,
    cover: String,
    authors: Vec<Item>,
    overview: String,
    description: String,
    details: Vec<Detail>,
    data: String,
}

pub fn book_row(book: Book, texts: Texts) -> Row {
    let names = book.authors.iter().take(2).map(|author| author.name.as_str());
    let names = names.collect::<Vec<_>>().join(", ");
    let year = book.year.map(|year| year.to_string()).unwrap_or_default();
    let stats = book.stats.filter(|stats| stats.ratings >= MIN_RATINGS);
    let rating = stats.and_then(|stats| stats.rating);
    Row {
        link: book_link(book.id, &book.language),
        detail: joined(&[&names, &year, texts.language(&book.language)]),
        author: book
            .authors
            .first()
            .map(|author| author.name.clone())
            .unwrap_or_default(),
        shared: String::new(),
        title: book.title,
        subtitle: book.subtitle.unwrap_or_default(),
        rating: rating.map(|rating| format!("★ {rating:.1}")).unwrap_or_default(),
        cover: sized(book.cover_path, 160),
    }
}

pub async fn search(
    Extension(snapshot): Loaded,
    Query(parameters): Query<Parameters>,
) -> Response {
    let query = parameters.q.trim();
    if query.is_empty() {
        return Redirect::to("/").into_response();
    }
    if isbn_key(query).is_some()
        && let Ok(IsbnMatch { book, .. }) = snapshot.isbn(query)
    {
        return Redirect::to(&book_link(book.id, &book.language)).into_response();
    }
    let page = parameters.p.min(MAX_RESULTS_PAGE);
    let options = Options {
        limit: Some(RESULTS_PER_PAGE),
        page: Some(page as u32 + 1),
        ..Options::default()
    };
    let found = snapshot.search(query, options).unwrap_or_default();
    let authors = match page {
        0 => {
            let options = Options { limit: Some(FOUND_AUTHORS), ..Options::default() };
            snapshot.search_authors(query, options).unwrap_or_default().results
        }
        _ => Vec::new(),
    };
    let texts = Texts::default();
    let authors = authors.into_iter().map(|author| {
        let born = author.born.map(|born| texts.with("born_year", &born.to_string()));
        let books = texts.count("books_count", author.work_count as usize);
        FoundAuthor {
            detail: joined(&[&born.unwrap_or_default(), &books]),
            photo: sized(snapshot.photo_path(author.id), 96),
            id: author.id,
            name: author.name,
        }
    });
    let base = format!("/search?q={}", encoded(query));
    let has_more = found.more && page < MAX_RESULTS_PAGE;
    render(Results {
        texts,
        query: query.to_string(),
        encoded: encoded(query),
        authors: authors.collect(),
        rows: found.results.into_iter().map(|book| book_row(book, texts)).collect(),
        previous: page.checked_sub(1).map(|page| page_link(&base, page)),
        next: has_more.then(|| page_link(&base, page + 1)),
    })
}

fn encoded(text: &str) -> String {
    let encode = |byte: u8| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
            char::from(byte).to_string()
        }
        b' ' => "+".to_string(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

pub async fn isbn(Extension(snapshot): Loaded, Path(isbn): Path<String>) -> Response {
    match snapshot.isbn(&isbn) {
        Ok(IsbnMatch { book, .. }) => {
            Redirect::to(&book_link(book.id, &book.language)).into_response()
        }
        Err(_) => not_found(),
    }
}

pub async fn random(Extension(snapshot): Loaded, headers: HeaderMap) -> Response {
    let accepted = headers.get(header::ACCEPT_LANGUAGE);
    let accepted = accepted.and_then(|value| value.to_str().ok()).unwrap_or_default();
    let language = accepted_language(&snapshot, accepted).unwrap_or("en");
    let options = Options {
        language: Some(language),
        sort: Some(Sort::Random),
        limit: Some(1),
        ..Options::default()
    };
    let found = snapshot.search("", options).unwrap_or_default();
    let Some(book) = found.results.first() else { return not_found() };
    let target = Redirect::to(&book_link(book.id, &book.language));
    ([(header::CACHE_CONTROL, "no-store")], target).into_response()
}

fn accepted_language<'a>(snapshot: &Snapshot, accepted: &'a str) -> Option<&'a str> {
    let mut codes = accepted.split(',').map(|language| {
        match language.trim().split(['-', ';']).next().unwrap_or_default() {
            "nb" | "nn" => "no",
            code => code,
        }
    });
    codes.find(|code| snapshot.books.language(code).is_some())
}

pub async fn language(
    Extension(snapshot): Loaded,
    Path(code): Path<String>,
    Query(parameters): Query<Parameters>,
) -> Response {
    let Some(index) = snapshot.books.language(&code) else { return not_found() };
    let listed = snapshot.books.listed(index);
    let popular = &listed[..listed.len().min(POPULAR)];
    let base = format!("/language/{code}");
    let page = parameters.p.min(MAX_PAGE);
    let Some(pager) = Pager::new(&base, page, popular.len()) else { return moved(base) };
    let texts = Texts::of(&code);
    let shown = popular[pager.shown.clone()].iter();
    render(List {
        texts,
        link: pager.link,
        name: native_name(&code).to_string(),
        note: texts.count("books_in_language", listed.len()),
        drawing: "languages".to_string(),
        start: pager.shown.start,
        tags: if page == 0 { tags(&snapshot, &code) } else { Vec::new() },
        rows: shown.map(|&number| row(&snapshot, number, texts)).collect(),
        previous: pager.previous,
        next: pager.next,
    })
}

fn tags(snapshot: &Snapshot, code: &str) -> Vec<(String, Item)> {
    let options = Options { language: Some(code), ..Options::default() };
    let tags = snapshot.tags(options).unwrap_or_default().into_iter();
    let item = |tag: CatalogueTag| {
        let link = tag_link(&tag.slug, code);
        (tag.slug, Item { link, text: tag.label })
    };
    tags.map(item).collect()
}

pub async fn tag_in_english(
    Extension(snapshot): Loaded,
    Path(slug): Path<String>,
) -> Response {
    let english = snapshot.books.language("en");
    match english.and_then(|english| snapshot.tag_of(english, &slug)) {
        Some(tag) => moved(tag_link(&tag.slug, "en")),
        None => not_found(),
    }
}

pub async fn tagged_books(
    Extension(snapshot): Loaded,
    Path((slug, code)): Path<(String, String)>,
    Query(parameters): Query<Parameters>,
) -> Response {
    let Some(language) = snapshot.books.language(&code) else { return not_found() };
    let Some(tag) = snapshot.tag_of(language, &slug) else {
        return tag_in_english(Extension(snapshot), Path(slug)).await;
    };
    let listed = snapshot.books.listed(language);
    let tagged = snapshot.books.tagged(tag);
    let popular = &tagged[..tagged.len().min(POPULAR)];
    let base = tag_link(&slug, &code);
    let page = parameters.p.min(MAX_PAGE);
    let Some(pager) = Pager::new(&base, page, popular.len()) else { return moved(base) };
    let texts = Texts::of(&code);
    let shown = popular[pager.shown.clone()].iter().map(|&place| listed[place as usize]);
    render(List {
        texts,
        link: pager.link,
        name: tag.label.clone(),
        note: texts.count("books_in_language", tagged.len()),
        drawing: slug,
        start: pager.shown.start,
        tags: Vec::new(),
        rows: shown.map(|number| row(&snapshot, number, texts)).collect(),
        previous: pager.previous,
        next: pager.next,
    })
}

pub async fn chosen_books(
    Extension(snapshot): Loaded,
    Path((list, code)): Path<(String, String)>,
    Query(parameters): Query<Parameters>,
) -> Response {
    if snapshot.books.language(&code).is_none() {
        return not_found();
    }
    let texts = Texts::of(&code);
    let page = parameters.p.min(MAX_PAGE);
    let start = page * PER_PAGE;
    let options = Options {
        language: Some(&code),
        limit: Some(PER_PAGE as u32),
        page: Some(page as u32 + 1),
        ..Options::default()
    };
    let search = |options| {
        let found = snapshot.search("", options).unwrap_or_default();
        let rows = found.results.into_iter().map(|book| book_row(book, texts));
        (rows.collect::<Vec<_>>(), found.more)
    };
    let (name, (rows, has_more)) = match list.as_str() {
        "recent" => {
            let year_from = Some(current_year() - 1);
            (texts.get("home_recent"), search(Options { year_from, ..options }))
        }
        "rated" => {
            let sort = Some(Sort::Rating);
            (texts.get("home_highest_rated"), search(Options { sort, ..options }))
        }
        "series" => {
            let first = first_volumes(&snapshot, &code, start + PER_PAGE + 1);
            let shown = first.iter().skip(start).take(PER_PAGE);
            let rows = shown.map(|&number| row(&snapshot, number, texts));
            let has_more = first.len() > start + PER_PAGE;
            (texts.get("home_start_series"), (rows.collect(), has_more))
        }
        _ => return not_found(),
    };
    let base = format!("/books/{list}/{code}");
    if page > 0 && rows.is_empty() {
        return moved(base);
    }
    render(List {
        texts,
        link: page_link(&base, page),
        name: name.to_string(),
        note: native_name(&code).to_string(),
        drawing: list,
        start,
        tags: Vec::new(),
        rows,
        previous: page.checked_sub(1).map(|page| page_link(&base, page)),
        next: (has_more && page < MAX_PAGE).then(|| page_link(&base, page + 1)),
    })
}

pub fn native_name(code: &str) -> &'static str {
    let found = NATIVE_NAMES.iter().find(|(known, _)| *known == code);
    found.map_or_else(|| Texts::default().language(code), |(_, name)| name)
}

pub async fn series(
    Extension(snapshot): Loaded,
    Path(path): Path<String>,
    Query(parameters): Query<Parameters>,
) -> Response {
    let Some((id, code)) = number_and_code(&path) else { return not_found() };
    let options = Options { language: code, ..Options::default() };
    let Ok(view) = snapshot.series(id, options) else { return not_found() };
    let base = format!("/series/{}/{}", view.id, view.language);
    if view.id != id || code != Some(view.language.as_str()) {
        return moved(base);
    }
    let total = view.works.len();
    let texts = Texts::of(&view.language);
    let page = parameters.p.min(MAX_PAGE);
    let Some(pager) = Pager::new(&base, page, total) else { return moved(base) };

    let mut seen = Vec::new();
    let authors = view.works.iter().filter_map(|volume| {
        let author = volume.book.authors.first()?;
        let is_new = !seen.contains(&author.id);
        seen.push(author.id);
        is_new.then(|| Item {
            text: author.name.clone(),
            link: format!("/author/{}/{}", author.id, view.language),
        })
    });
    let authors: Vec<Item> = authors.take(SERIES_AUTHORS).collect();
    let names: Vec<&str> = authors.iter().map(|author| author.text.as_str()).collect();
    let by = |names: &str| {
        if names.is_empty() {
            String::new()
        } else {
            format!(" {}", texts.with("by", names))
        }
    };
    let order = texts.count("series_order", total);
    let note = format!("{order}{}", by(&names.join(", ")));
    let shown = &view.works[pager.shown.clone()];
    let titles =
        shown.iter().take(SUMMARY_TITLES).map(|volume| volume.book.title.as_str());
    let summary = format!("{note}: {}", titles.collect::<Vec<_>>().join(", "));
    let parts = shown.iter().map(|volume| {
        let url = format!("{SITE}{}", book_link(volume.book.id, &volume.book.language));
        json!({ "@type": "Book", "name": volume.book.title, "position": volume.position, "url": url })
    });
    let writers = authors.iter().map(|author| {
        json!({ "@type": "Person", "name": author.text, "url": format!("{SITE}{}", author.link) })
    });
    let data = linked_data(json!({
        "@type": "BookSeries",
        "name": view.name,
        "url": format!("{SITE}{}", pager.link),
        "author": writers.collect::<Vec<_>>(),
        "hasPart": parts.collect::<Vec<_>>(),
    }));
    let rows = shown.iter().map(|volume| {
        let row = book_row(volume.book.clone(), texts);
        Row { detail: format!("#{} · {}", volume.position, row.detail), ..row }
    });
    let text = snapshot.edited(Kind::Series, view.id, "summary", &view.language);
    let page = SeriesPage {
        texts,
        by: by(names.first().copied().unwrap_or_default()),
        text: text.unwrap_or_default().to_string(),
        alternates: series_languages(&snapshot, view.id),
        link: pager.link,
        rows: rows.collect(),
        previous: pager.previous,
        next: pager.next,
        name: view.name,
        books: texts.count("books_count", total),
        note,
        summary,
        authors,
        data,
    };
    tagged(render(page), tag(SERIES, id))
}

pub fn series_link(snapshot: &Snapshot, id: u32, code: Option<&str>) -> Option<String> {
    let options = Options { language: code, ..Options::default() };
    let view = snapshot.series(id, options).ok()?;
    Some(format!("/series/{}/{}", view.id, view.language))
}

fn series_languages(snapshot: &Snapshot, id: u32) -> Vec<(String, String)> {
    let Some(group) = snapshot.books.group(id) else { return Vec::new() };
    let members = snapshot.books.members(group).iter();
    let editions = members.map(|&member| snapshot.books.edition(member));
    let listed = editions.filter(|edition| edition.series().is_some());
    let codes = listed.map(|edition| snapshot.code(edition).to_string());
    codes.map(|code| (code.clone(), format!("/series/{id}/{code}"))).collect()
}

pub async fn new_book(
    Extension(site): Extension<Arc<Site>>,
    Extension(snapshot): Loaded,
    Path(id): Path<u32>,
) -> Response {
    let overlay = site.edits.overlay();
    let all = |field: &str| -> Vec<String> {
        let edits = overlay.about(NEW, id).filter(|edit| edit.field == field);
        edits.map(|edit| edit.value.clone()).collect()
    };
    let first = |field: &str| all(field).into_iter().next().unwrap_or_default();
    let title = first("title");
    if title.is_empty() {
        return not_found();
    }
    let authors = all("author").into_iter().map(|name| {
        let index = snapshot.books.author_of_name(&name);
        let link =
            index.map(|index| format!("/author/{}", snapshot.author_number(index)));
        Item { text: name, link: link.unwrap_or_default() }
    });
    let authors: Vec<Item> = authors.collect();
    let texts = Texts::of(&first("language"));
    let details = NEW_FIELDS.into_iter().map(|(field, label)| {
        let edits = overlay.about(NEW, id).filter(|edit| edit.field == field);
        let items = edits.map(|edit| Item {
            text: match (field, edit.detail.as_str()) {
                ("series", volume) if !volume.is_empty() => {
                    format!("{} #{volume}", edit.value)
                }
                _ => edit.value.clone(),
            },
            link: String::new(),
        });
        Detail { label: texts.get(label), items: items.collect() }
    });
    let cover = match first("cover").as_str() {
        "" => String::new(),
        image => format!("/i/{image}/320.avif"),
    };
    let data = linked_data(json!({
        "@type": "Book",
        "name": title,
        "url": format!("{SITE}/new/{id}"),
        "author": authors.iter()
            .map(|author| json!({ "@type": "Person", "name": author.text })).collect::<Vec<_>>(),
        "inLanguage": first("language"),
        "datePublished": first("first_published"),
        "description": first("summary"),
        "isbn": first("isbn"),
    }));
    let page = NewPage {
        texts,
        id,
        overview: joined(&[
            &first("first_published"),
            texts.language(&first("language")),
        ]),
        description: first("summary"),
        details: details.filter(|detail| !detail.items.is_empty()).collect(),
        title,
        cover,
        authors,
        data,
    };
    tagged(render(page), tag(NEW, id))
}
