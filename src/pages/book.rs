// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    covers::{self, Covers},
    data::{
        Kind,
        recommend::{InLanguage, Reason, Suggestion},
    },
    edits::{NEW, WORK, tag},
    views::{Offer, Options, WorkView, added_number},
};
use books::isbn::isbn13;
use std::time::Duration;

const PREPARED_PER_LANGUAGE: usize = 2000;
const PREPARE_DELAY: Duration = Duration::from_secs(60);
const SHELF_BOOKS: usize = 12;
const SIMILAR_BOOKS: usize = 8;
const SUMMARY_TAGS: usize = 3;

pub struct Shown {
    link: String,
    name: String,
    books: String,
    show_all: String,
    more: String,
    rows: Vec<Row>,
}

pub struct Other {
    code: String,
    language: &'static str,
    link: String,
    title: String,
    text: String,
}

struct Printing {
    year: String,
    publisher: String,
    format: String,
    pages: String,
    language: &'static str,
    translator: String,
    narrator: String,
    price: String,
    isbn: String,
}

#[derive(Template)]
#[template(path = "book.html")]
struct BookPage {
    texts: Texts,
    headline: String,
    summary: String,
    link: String,
    code: String,
    title: String,
    subtitle: String,
    cover: String,
    icon: String,
    authors: Vec<Item>,
    overview: String,
    stats: String,
    links: Vec<Item>,
    stores: Vec<Item>,
    free: String,
    description: String,
    is_translated: bool,
    tags: Vec<Item>,
    tone: &'static str,
    details: Vec<Detail>,
    others: Vec<Other>,
    series: Option<Shown>,
    more: Option<Shown>,
    rows: Vec<Row>,
    printings: Vec<Printing>,
    data: String,
    crumbs: String,
}

pub async fn book_or_cover(
    Extension(site): Extension<Arc<Site>>,
    Extension(snapshot): Loaded,
    Path(path): Path<String>,
) -> Response {
    if let Some((id, code)) = number_and_code(&path) {
        return book(&snapshot, id, code);
    }
    let parts: Vec<&str> = path.split('/').collect();
    let [id, code, file] = parts[..] else { return not_found() };
    let Ok(id) = id.parse() else { return not_found() };
    cover(&site, &snapshot, (id, code, file)).await
}

async fn cover(
    site: &Site,
    snapshot: &Snapshot,
    (id, code, file): (u32, &str, &str),
) -> Response {
    if let Some(number) = added_number(id) {
        let overlay = site.edits.overlay();
        let image = overlay.about(NEW, number).find(|edit| edit.field == "cover");
        let image = image.map_or("none", |edit| edit.value.as_str());
        return site.edits.edited_image(image, file).await;
    }
    let books = &snapshot.books;
    let group = books.group(id);
    let number = group.zip(books.language(code));
    let Some(number) = number.and_then(|(group, language)| books.member(group, language))
    else {
        return not_found();
    };
    let edition = books.edition(number);
    let work = snapshot.id(edition);
    if let Some(image) = snapshot.edited(Kind::Work, work, "cover", code) {
        let image = image.to_string();
        return tagged(site.edits.edited_image(&image, file).await, tag(WORK, work));
    }
    let sources = cover_sources(snapshot, number);
    tagged(site.covers.book(sources, file).await, tag(WORK, work))
}

fn cover_sources(snapshot: &Snapshot, number: u32) -> Vec<Vec<String>> {
    let books = &snapshot.books;
    let edition = books.edition(number);
    let isbns: Vec<String> =
        books.details(number).isbns.iter().map(|&key| isbn13(key)).collect();
    covers::sources(edition.cover, edition.cover_source, &isbns)
}

/// Keeps the covers of the most read books of every language ready.
pub async fn prepare_covers(covers: Arc<Covers>) {
    let mut prepared = String::new();
    loop {
        tokio::time::sleep(PREPARE_DELAY).await;
        let Some(snapshot) = data::current() else { continue };
        if snapshot.books.release == prepared {
            continue;
        }
        prepared.clone_from(&snapshot.books.release);
        drop(snapshot);
        for place in 0..PREPARED_PER_LANGUAGE {
            let Some(snapshot) = data::current() else { break };
            for language in 0..snapshot.books.languages.len() as u8 {
                let Some(&number) = snapshot.books.listed(language).get(place) else {
                    continue;
                };
                let edition = snapshot.books.edition(number);
                if edition.has_cover() {
                    covers.prepare(cover_sources(&snapshot, number)).await;
                }
            }
        }
    }
}

pub fn canonical(snapshot: &Snapshot, id: u32, code: Option<&str>) -> Option<String> {
    if let Some(number) = added_number(id) {
        return Some(format!("/new/{number}"));
    }
    let books = &snapshot.books;
    let current = snapshot.current_work(id)?;
    let group = books.group(current)?;
    let wanted = code.and_then(|code| books.language(code));
    let member = wanted.and_then(|language| books.member(group, language));
    let number = member.unwrap_or_else(|| books.shown(group, None));
    Some(book_link(current, snapshot.code(books.edition(number))))
}

fn book(snapshot: &Snapshot, id: u32, code: Option<&str>) -> Response {
    let Some(link) = canonical(snapshot, id, code) else { return not_found() };
    let Some(code) = code.filter(|code| link == book_link(id, code)) else {
        return moved(link);
    };
    let books = &snapshot.books;
    let language = books.language(code).expect("canonical languages are known");
    let group = books.group(id).expect("canonical books are known");
    let number = books.member(group, language).expect("canonical editions are known");
    let options = Options { language: Some(code), ..Options::default() };
    let Ok(work) = snapshot.work(id, options) else { return not_found() };
    let work = WorkView { editions: snapshot.all_editions(id, number), ..work };
    tagged(page(snapshot, number, work), tag(WORK, id))
}

fn page(snapshot: &Snapshot, number: u32, work: WorkView) -> Response {
    let books = &snapshot.books;
    let (edition, card) = snapshot.card(number);
    let code = work.book.language.clone();
    let link = book_link(work.book.id, &code);
    let texts = Texts::of(&code);
    let authors = snapshot.authors(edition, &card);

    let mut excluded = vec![edition.group];
    let series = snapshot.series_of(edition).map(|series| {
        excluded.extend(
            series.volumes.iter().map(|&(_, number)| books.edition(number).group),
        );
        let shown = series.volumes.iter().take(SHELF_BOOKS);
        let total = series.volumes.len();
        let api = format!("/api/v1/series/{}?language={code}", series.id);
        Shown {
            link: format!("/series/{}/{code}", series.id),
            name: series.name.to_string(),
            books: texts.count("books_count", total),
            show_all: texts.count("show_all", total),
            more: if total > SHELF_BOOKS { api } else { String::new() },
            rows: shown.map(|&(_, number)| row(snapshot, number, texts)).collect(),
        }
    });
    let more = authors.first().map(|&(author, name)| {
        let works = snapshot.author_editions(author, Some(edition.language)).into_iter();
        let works = works.filter(|&work| !excluded.contains(&books.edition(work).group));
        let works: Vec<u32> = works.take(SHELF_BOOKS).collect();
        Shown {
            link: format!("/author/{}/{code}", snapshot.author_number(author)),
            name: name.to_string(),
            books: String::new(),
            show_all: String::new(),
            more: String::new(),
            rows: works.iter().map(|&work| row(snapshot, work, texts)).collect(),
        }
    });
    let similar = similar(snapshot, number, texts);

    let links = links(&work);
    let free = links.iter().find(|link| link.text == "Project Gutenberg");
    let free = free.map(|link| link.link.clone()).unwrap_or_default();
    let label = work
        .series
        .as_ref()
        .map(|series| format!("{} #{}", series.name, series.position));
    let label = label.unwrap_or_default();
    let is_named =
        work.series.as_ref().is_some_and(|series| card.title.contains(&series.name));
    let named =
        if is_named || label.is_empty() { String::new() } else { format!("({label})") };
    let by = authors.first().map(|(_, name)| texts.with("by", name)).unwrap_or_default();
    let headline = [card.title, &named, &by].map(str::trim).join(" ");
    let headline = headline.split_whitespace().collect::<Vec<_>>().join(" ");
    let year = work.book.year.map(|year| year.to_string()).unwrap_or_default();
    let overview = joined(&[&year, texts.language(&code), &label]);
    let stats = stats(&work, texts);
    let tags = work.tags.iter().map(|tag| Item {
        text: tag.label.clone(),
        link: snapshot
            .tag_of(edition.language, &tag.slug)
            .map(|known| tag_link(&known.slug, &code))
            .unwrap_or_default(),
    });
    let tags: Vec<Item> = tags.collect();
    let genres = tags.iter().take(SUMMARY_TAGS).map(|tag| tag.text.as_str());
    let genres = genres.collect::<Vec<_>>().join(", ");
    let description =
        work.description.as_ref().map(|text| text.text.clone()).unwrap_or_default();
    let known = joined(&[&overview, &genres, &stats]);
    let ebook = texts.get("free_ebook");
    let (headline, lead) = match free.is_empty() {
        true => (headline.clone(), headline),
        false => (format!("{headline} · {ebook}"), format!("{ebook}: {headline}")),
    };
    let summary = format!("{lead}. {}", [description.as_str(), &known].join(" ").trim());

    let page = BookPage {
        texts,
        headline,
        summary,
        link,
        title: card.title.to_string(),
        subtitle: card.subtitle.to_string(),
        cover: sized(snapshot.cover_path(edition), 320),
        icon: sized(snapshot.cover_path(edition), 160),
        authors: authors
            .iter()
            .map(|&(author, name)| Item {
                text: name.to_string(),
                link: format!("/author/{}/{code}", snapshot.author_number(author)),
            })
            .collect(),
        overview,
        stats,
        free,
        description,
        is_translated: work.translated,
        tags,
        tone: drawings::tone_of(work.tags.iter().map(|tag| tag.slug.as_str())),
        details: details(&work, texts),
        others: others(&work, texts),
        series,
        more,
        rows: similar,
        printings: printings(&work, texts),
        links,
        stores: stores(&work.buy),
        code,
        data: String::new(),
        crumbs: String::new(),
    };
    let (data, crumbs) = (data(&page, &work), crumbs(&page));
    render(BookPage { data, crumbs, ..page })
}

fn similar(snapshot: &Snapshot, number: u32, texts: Texts) -> Vec<Row> {
    let language = snapshot.books.edition(number).language;
    let source = InLanguage { snapshot, language };
    let similar = snapshot.similar(number, SIMILAR_BOOKS).into_iter();
    let rows = similar.filter_map(|Suggestion { id, reason }| {
        let Reason::Alike { tags, .. } = reason else { return None };
        let shared = tags.iter().filter_map(|slug| snapshot.tag_of(language, slug));
        let shared: Vec<&str> = shared.map(|tag| tag.label.as_str()).collect();
        let row = row(snapshot, source.number(id)?, texts);
        Some(Row { shared: shared.join(", "), ..row })
    });
    rows.collect()
}

fn stats(work: &WorkView, texts: Texts) -> String {
    let Some(stats) = &work.book.stats else { return String::new() };
    let ratings = texts.count("ratings_from", stats.ratings as usize);
    let rating = stats.rating.filter(|_| stats.ratings >= MIN_RATINGS);
    let rating = rating.map(|rating| format!("★ {rating:.1} {ratings}"));
    let readers =
        (stats.readers > 0).then(|| texts.count("readers_count", stats.readers as usize));
    let listed = work.editions.len();
    let count = listed.max(stats.editions as usize);
    let editions = (count > 1).then(|| {
        let known = texts.count("editions_count", count);
        match listed < count {
            true => {
                format!("{known}, {}", texts.with("listed", &listed.to_string()))
            }
            false => known,
        }
    });
    let found = [rating, readers, editions].into_iter().flatten();
    found.collect::<Vec<_>>().join(" · ")
}

pub fn record_links(
    records: &[crate::views::Record],
    links: &[crate::views::Link],
) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    let records = records.iter().filter_map(|record| {
        Some((crate::views::site_name(&record.source).to_string(), record.url.clone()?))
    });
    let researched = links.iter().map(|link| (link.label.clone(), link.url.clone()));
    for (text, link) in records.chain(researched).filter(|(text, _)| !text.is_empty()) {
        if !found.iter().any(|known| known.text == text) {
            found.push(Item { text, link });
        }
    }
    found
}

fn links(work: &WorkView) -> Vec<Item> {
    record_links(&work.records, &work.links)
}

fn stores(offers: &[Offer]) -> Vec<Item> {
    let items = offers.iter().map(|offer| {
        let is_twice =
            offers.iter().filter(|other| other.store == offer.store).count() > 1;
        let country = offer.country.filter(|_| is_twice);
        let price = offer.price.as_ref();
        let parts = [
            Some(offer.store.clone()),
            country.map(|country| format!("({country})")),
            price.map(|price| format!("{} {}", price.currency, price.amount)),
        ];
        let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
        Item { text, link: offer.url.clone() }
    });
    items.collect()
}

fn details(work: &WorkView, texts: Texts) -> Vec<Detail> {
    let all = |label: &str, found: Vec<String>| Detail {
        label: texts.get(&format!("detail_{label}")),
        items: plain(found),
    };
    let one = |label, text: Option<String>| all(label, text.into_iter().collect());
    let named = |label, names: &[String]| {
        all(label, names.iter().map(|name| texts.capitalized(name)).collect())
    };
    let number = |label, number: Option<u32>| {
        one(label, number.map(|number| texts.number(number as usize)))
    };
    let contributors = crate::views::other_contributors(work)
        .map(|person| format!("{} ({})", person.name, texts.name(&person.role)));
    let adaptations = work.adaptations.iter().map(|adaptation| {
        let year = adaptation.year.map(|year| year.to_string()).unwrap_or_default();
        let medium = adaptation.medium.as_deref().map(|name| texts.name(name));
        let detail = joined(&[medium.unwrap_or_default(), &year]);
        if detail.is_empty() {
            adaptation.title.clone()
        } else {
            format!("{} ({detail})", adaptation.title)
        }
    });
    let awards = work.awards.iter().map(|award| {
        let result = award.result.as_deref().map(|name| texts.name(name));
        let year = award.year.map(|year| year.to_string()).unwrap_or_default();
        joined(&[&award.name, result.unwrap_or_default(), &year])
    });
    let form = work.form.as_deref().and_then(|form| form.split(" [").next());
    let form = form.map(str::to_string);
    let settings = work.settings.iter().map(|place| texts.place(place));
    let related = work.related.iter().map(|related| related.title.clone());
    let found = [
        one(
            "original_title",
            work.original_title.clone().filter(|title| *title != work.book.title),
        ),
        all("translated_by", work.translators.clone()),
        all("contributors", contributors.collect()),
        one("first_published", work.first_published.map(|year| year.to_string())),
        named("form", form.as_slice()),
        named("audience", work.audience.as_slice()),
        number("pages", work.pages),
        number("words", work.words),
        named("narration", work.narration.as_slice()),
        named("pace", work.pace.as_slice()),
        all("setting", settings.collect()),
        named("period", &work.periods),
        all("characters", work.characters.clone()),
        named("content_notes", &work.content_notes),
        all("awards", awards.collect()),
        all("adaptations", adaptations.collect()),
        all("related_books", related.collect()),
    ];
    found.into_iter().filter(|detail| !detail.items.is_empty()).collect()
}

fn others(work: &WorkView, texts: Texts) -> Vec<Other> {
    let own = &work.book.language;
    let text_in = |known: &[crate::views::Text], code: &str| {
        let found = known.iter().find(|text| text.language == code);
        found.map(|text| text.text.clone()).unwrap_or_default()
    };
    let mut codes: Vec<&str> =
        work.languages.iter().map(|title| title.language.as_str()).collect();
    let more =
        work.descriptions.iter().chain(&work.titles).map(|text| text.language.as_str());
    for code in more {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    let others = codes.into_iter().filter(|code| code != own).map(|code| {
        let edition = work.languages.iter().find(|title| title.language == code);
        let title = edition.map(|edition| edition.title.clone());
        Other {
            code: code.to_string(),
            language: texts.language(code),
            link: edition.map(|_| book_link(work.book.id, code)).unwrap_or_default(),
            title: title.unwrap_or_else(|| text_in(&work.titles, code)),
            text: text_in(&work.descriptions, code),
        }
    });
    others.collect()
}

/// The editions in the language of the page come first, then the others by language.
fn printings(work: &WorkView, texts: Texts) -> Vec<Printing> {
    let language = |code: Option<&str>| code.map(|code| texts.language(code));
    let mut editions: Vec<_> = work.editions.iter().collect();
    editions.sort_by_key(|edition| {
        let code = edition.language.as_deref();
        (code != Some(work.book.language.as_str()), code.is_none(), language(code))
    });
    let printings = editions.into_iter().map(|edition| {
        let price = edition.list_price.as_ref();
        let price = price.map(|price| format!("{} {}", price.currency, price.amount));
        Printing {
            year: edition.year.map(|year| year.to_string()).unwrap_or_default(),
            publisher: edition.publisher.clone().unwrap_or_default(),
            format: formats(&edition.formats, texts),
            pages: edition.pages.map(|pages| pages.to_string()).unwrap_or_default(),
            language: language(edition.language.as_deref()).unwrap_or_default(),
            translator: edition.translator.clone().unwrap_or_default(),
            narrator: edition.narrator.clone().unwrap_or_default(),
            price: price.unwrap_or_default(),
            isbn: edition.isbn.clone().unwrap_or_default(),
        }
    });
    printings.collect()
}

fn formats(formats: &[String], texts: Texts) -> String {
    let name =
        |format: &String| texts.get(&format!("format_{}", format.replace(' ', "_")));
    formats.iter().map(name).collect::<Vec<_>>().join(", ")
}

fn crumbs(page: &BookPage) -> String {
    let series =
        page.series.as_ref().map(|series| (series.name.as_str(), series.link.clone()));
    let trail = [
        Some((page.texts.get("books"), "/".to_string())),
        Some((page.texts.language(&page.code), format!("/language/{}", page.code))),
        series,
        Some((page.title.as_str(), page.link.clone())),
    ];
    let items = trail.into_iter().flatten().zip(1..).map(|((name, link), position)| {
        let item = format!("{SITE}{link}");
        json!({ "@type": "ListItem", "position": position, "name": name, "item": item })
    });
    let items: Vec<Value> = items.collect();
    linked_data(json!({ "@type": "BreadcrumbList", "itemListElement": items }))
}

fn data(page: &BookPage, work: &WorkView) -> String {
    let authors = page.authors.iter().map(|author| {
        json!({ "@type": "Person", "name": author.text, "url": format!("{SITE}{}", author.link) })
    });
    let series = page.series.as_ref().map(|series| {
        json!({ "@type": "BookSeries", "name": series.name, "url": format!("{SITE}{}", series.link) })
    });
    let rating = work.book.stats.as_ref().filter(|stats| stats.ratings >= MIN_RATINGS);
    let rating = rating.map(|stats| {
        json!({
            "@type": "AggregateRating",
            "ratingValue": format!("{:.1}", stats.rating.unwrap_or_default()),
            "ratingCount": stats.ratings,
            "bestRating": 5,
        })
    });
    let image = (!page.cover.is_empty()).then(|| format!("{SITE}{}", page.cover));
    let published = work.first_published.or(work.book.year);
    let genres = page.tags.iter().map(|tag| tag.text.as_str()).collect::<Vec<_>>();
    linked_data(json!({
        "@type": "Book",
        "name": page.title,
        "alternativeHeadline": page.subtitle,
        "url": format!("{SITE}{}", page.link),
        "author": authors.collect::<Vec<_>>(),
        "inLanguage": page.code,
        "datePublished": published.map(|year| year.to_string()),
        "description": page.description,
        "image": image,
        "isbn": work.isbns.first(),
        "isPartOf": series,
        "position": work.series.as_ref().map(|series| series.position),
        "aggregateRating": rating,
        "genre": genres,
        "keywords": genres.join(", "),
        "sameAs": page.links.iter().map(|link| link.link.as_str()).collect::<Vec<_>>(),
        "translator": work.translators.iter()
            .map(|name| json!({ "@type": "Person", "name": name })).collect::<Vec<_>>(),
        "character": work.characters.iter()
            .map(|name| json!({ "@type": "Person", "name": name })).collect::<Vec<_>>(),
        "contentLocation": work.settings.iter()
            .map(|name| json!({ "@type": "Place", "name": name })).collect::<Vec<_>>(),
        "numberOfPages": work.pages,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Book, Edition};

    #[test]
    fn editions_in_the_language_of_the_page_come_first() {
        let edition = |code: &str, year| Edition {
            language: Some(code.into()),
            year: Some(year),
            ..Edition::default()
        };
        let work = WorkView {
            book: Book { language: "de".into(), ..Book::default() },
            editions: vec![
                edition("sv", 2001),
                edition("en", 2002),
                edition("de", 2003),
                edition("en", 1999),
                Edition { language: None, ..edition("", 1998) },
            ],
            ..WorkView::default()
        };
        let years = printings(&work, Texts::of("de")).into_iter().map(|known| known.year);
        assert_eq!(years.collect::<Vec<_>>(), ["2003", "2002", "1999", "2001", "1998"]);
    }
}
