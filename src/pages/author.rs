// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::{book::record_links, *};
use crate::{
    data::Kind,
    edits::{AUTHOR, tag},
    views::{AuthorView, Options},
};
use std::collections::HashSet;

const SERIES_WORKS: usize = 100;

#[derive(Template)]
#[template(path = "author.html")]
struct AuthorPage {
    texts: Texts,
    name: String,
    all_books: String,
    in_catalogue: String,
    contents: String,
    dates: String,
    names: String,
    photo: String,
    bio: String,
    is_translated: bool,
    details: Vec<Detail>,
    links: Vec<Item>,
    awards: Vec<String>,
    series: Vec<Item>,
    alternates: Vec<(String, String)>,
    link: String,
    data: String,
    rows: Vec<Row>,
    previous: Option<String>,
    next: Option<String>,
}

pub async fn author_or_photo(
    Extension(site): Extension<Arc<Site>>,
    Extension(snapshot): Loaded,
    Path(path): Path<String>,
    Query(parameters): Query<Parameters>,
) -> Response {
    match number_and_code(&path) {
        Some((number, Some(file))) if file.ends_with(".avif") => {
            tagged(photo(&site, &snapshot, number, file).await, tag(AUTHOR, number))
        }
        Some((number, code)) => {
            let page = parameters.p.min(MAX_PAGE);
            tagged(author(&snapshot, number, code, page), tag(AUTHOR, number))
        }
        None => not_found(),
    }
}

async fn photo(site: &Site, snapshot: &Snapshot, number: u32, file: &str) -> Response {
    match snapshot.edited(Kind::Author, number, "photo", "") {
        Some(image) => site.edits.edited_image(image, file).await,
        None => site.covers.author(number, file).await,
    }
}

pub fn canonical(snapshot: &Snapshot, number: u32, code: Option<&str>) -> Option<String> {
    let (index, language) = place(snapshot, number, code)?;
    let id = snapshot.author_number(index);
    Some(format!("/author/{id}/{}", snapshot.books.code(language)))
}

fn place(snapshot: &Snapshot, number: u32, code: Option<&str>) -> Option<(u32, u8)> {
    let books = &snapshot.books;
    let current = snapshot.current_author(number).unwrap_or(number);
    let index = books.author_of_number(current)?;
    let wanted = match code {
        Some(code) => Some(books.language(code)?),
        None => None,
    };
    let languages: Vec<u8> = books.author_languages(index).collect();
    let language = wanted.filter(|language| languages.contains(language));
    Some((index, language.unwrap_or(languages[0])))
}

fn author(snapshot: &Snapshot, number: u32, code: Option<&str>, page: usize) -> Response {
    let books = &snapshot.books;
    let Some((index, language)) = place(snapshot, number, code) else {
        return not_found();
    };
    let own_code = books.code(language);
    let id = books.author(index).number;
    let base = format!("/author/{id}/{own_code}");
    if id != number || code != Some(own_code) {
        return moved(base);
    }
    let options = Options { language: Some(own_code), ..Options::default() };
    let Ok(view) = snapshot.author(id, options) else { return not_found() };
    let mut shown = snapshot.author_editions(index, Some(language));
    let Some(pager) = Pager::new(&base, page, shown.len()) else { return moved(base) };

    let texts = Texts::of(own_code);
    let series = series(snapshot, &shown, language, texts);
    shown.sort_by_key(|&number| {
        let edition = books.edition(number);
        (snapshot.year(edition).wrapping_sub(1), edition.language != language)
    });
    let rows =
        shown[pager.shown.clone()].iter().map(|&number| row(snapshot, number, texts));
    let photo = sized(snapshot.photo_path(id), 192);
    let alternates = books.author_languages(index).map(|language| {
        let code = books.code(language);
        (code.to_string(), format!("/author/{id}/{code}"))
    });
    let count = shown.len();
    let mut contents = texts.count("books_by_date", count);
    if !series.is_empty() {
        contents += &format!(", {}", texts.count("series_in_order", series.len()));
    }
    let page = AuthorPage {
        texts,
        name: view.name.clone(),
        all_books: texts.count("all_books", count),
        in_catalogue: texts.count("in_catalogue", count),
        contents,
        dates: match (view.born, view.died) {
            (None, None) => String::new(),
            (Some(born), None) => texts.with("born_year", &year_text(born, texts)),
            (None, Some(died)) => texts.with("died_year", &year_text(died, texts)),
            (Some(born), Some(died)) => {
                format!("{}–{}", year_text(born, texts), year_text(died, texts))
            }
        },
        names: view.names.join(" · "),
        bio: view.bio.clone().unwrap_or_default(),
        is_translated: view.translated,
        details: details(snapshot, &view, texts),
        links: record_links(&view.records, &view.links),
        awards: awards(&view, texts),
        series,
        alternates: alternates.collect(),
        link: pager.link,
        data: String::new(),
        rows: rows.collect(),
        previous: pager.previous,
        next: pager.next,
        photo,
    };
    render(AuthorPage { data: data(&page, &view), ..page })
}

fn series(snapshot: &Snapshot, works: &[u32], language: u8, texts: Texts) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    for &number in works.iter().take(SERIES_WORKS) {
        let Some(series) = snapshot.series_of(snapshot.books.edition(number)) else {
            continue;
        };
        let link = format!("/series/{}/{}", series.id, snapshot.books.code(language));
        if !found.iter().any(|known| known.link == link || known.text == series.name) {
            let books = texts.count("books_count", series.volumes.len());
            let text = format!("{} ({books})", series.name);
            found.push(Item { text, link });
        }
    }
    found
}

fn details(snapshot: &Snapshot, view: &AuthorView, texts: Texts) -> Vec<Detail> {
    let life = |date: &Option<String>, place: &Option<String>| {
        let date = date.as_deref().map(|date| date_text(date, texts)).unwrap_or_default();
        let place = place.as_deref().map(|place| texts.place(place)).unwrap_or_default();
        let parts = [date, place];
        vec![
            parts
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ]
    };
    let named = |names: &[String]| -> Vec<String> {
        names.iter().map(|name| texts.capitalized(name)).collect()
    };
    let found = [
        ("detail_born", life(&view.birth_date, &view.birthplace)),
        ("detail_died", life(&view.death_date, &view.deathplace)),
        ("detail_legal_name", view.legal_name.clone().into_iter().collect()),
        ("detail_nationality", named(&view.nationality)),
        ("detail_writes_in", named(&view.writing_languages)),
        ("detail_movement", named(&view.movements)),
        ("detail_occupations", named(&view.occupations)),
        ("detail_education", view.education.clone()),
    ];
    let found = found
        .into_iter()
        .map(|(label, found)| Detail { label: texts.get(label), items: plain(found) });
    let mut spellings = HashSet::new();
    let influences = view.influences.iter().filter(|name| {
        let letters = name.chars().filter(|letter| letter.is_alphabetic());
        spellings.insert(letters.collect::<String>().to_lowercase())
    });
    let influences = influences.map(|name| Item {
        text: name.clone(),
        link: author_link(snapshot, name).unwrap_or_default(),
    });
    let influences =
        Detail { label: texts.get("detail_influences"), items: influences.collect() };
    found.chain([influences]).filter(|detail| !detail.items.is_empty()).collect()
}

/// Libraries list a few books under a bare `Nietzsche`, who is not the one people mean.
fn author_index(snapshot: &Snapshot, name: &str) -> Option<u32> {
    if name.contains(char::is_whitespace) {
        return snapshot.books.author_of_name(name);
    }
    let options = Options { limit: Some(1), ..Options::default() };
    let found =
        snapshot.search_authors(name, options).ok()?.results.into_iter().next()?;
    let mut words = found.name.split(|letter: char| !letter.is_alphanumeric());
    let is_named = words.any(|word| word.to_lowercase() == name.to_lowercase());
    is_named.then(|| snapshot.books.author_of_number(found.id)).flatten()
}

pub(super) fn author_link(snapshot: &Snapshot, name: &str) -> Option<String> {
    let index = author_index(snapshot, name)?;
    let language = snapshot.books.author_languages(index).next()?;
    let code = snapshot.books.code(language);
    Some(format!("/author/{}/{code}", snapshot.author_number(index)))
}

fn awards(view: &AuthorView, texts: Texts) -> Vec<String> {
    type Results<'a> = Vec<(&'a str, Option<i32>)>;
    let mut groups: Vec<(&str, Results)> = Vec::new();
    for award in view.awards.iter().filter(|award| !award.name.contains(": ")) {
        let result = award.result.as_deref().unwrap_or("won");
        match groups.iter_mut().find(|(name, _)| *name == award.name) {
            Some((_, results)) => results.push((result, award.year)),
            None => groups.push((&award.name, vec![(result, award.year)])),
        }
    }
    let groups = groups.into_iter().map(|(name, mut results)| {
        results.sort_by_key(|&(result, year)| (result != "won", result, year));
        let same = results.chunk_by(|(left, _), (right, _)| left == right);
        let summaries = same.map(|same| {
            let years =
                same.iter().filter_map(|(_, year)| year.map(|year| year.to_string()));
            let years = years.collect::<Vec<_>>().join(", ");
            format!("{} {years}", texts.name(same[0].0)).trim().to_string()
        });
        format!("{name} — {}", summaries.collect::<Vec<_>>().join("; "))
    });
    groups.collect()
}

fn year_text(year: i32, texts: Texts) -> String {
    match year {
        ..0 => texts.with("years_bc", &year.abs().to_string()),
        _ => year.to_string(),
    }
}

fn date_text(date: &str, texts: Texts) -> String {
    if let Some(year) = date.strip_prefix('-') {
        let year = year.split('-').next().unwrap_or_default();
        return texts.with("years_bc", year.trim_start_matches('0'));
    }
    let date = date.trim_start_matches('0');
    let parts: Vec<&str> = date.split('-').collect();
    let [year, month, day] = parts[..] else { return date.to_string() };
    match (month.parse(), day.parse()) {
        (Ok(month @ 1..=12), Ok(1_u8..)) => {
            texts.date(day.trim_start_matches('0'), month, year)
        }
        _ => date.to_string(),
    }
}

fn data(page: &AuthorPage, view: &AuthorView) -> String {
    let named = |kind: &str, names: &[String]| {
        let names = names.iter().map(|name| json!({ "@type": kind, "name": name }));
        names.collect::<Vec<_>>()
    };
    let place = |name: &Option<String>| {
        name.as_ref().map(|name| json!({ "@type": "Place", "name": name }))
    };
    linked_data(json!({
        "@type": "Person",
        "name": page.name,
        "url": format!("{SITE}{}", page.link),
        "alternateName": view.names,
        "description": page.bio,
        "image": (!page.photo.is_empty()).then(|| format!("{SITE}{}", page.photo)),
        "sameAs": page.links.iter().map(|link| link.link.as_str()).collect::<Vec<_>>(),
        "birthDate": view.birth_date,
        "deathDate": view.death_date,
        "birthPlace": place(&view.birthplace),
        "deathPlace": place(&view.deathplace),
        "nationality": named("Country", &view.nationality),
        "award": page.awards,
        "jobTitle": view.occupations,
        "hasOccupation": named("Occupation", &view.occupations),
        "alumniOf": named("EducationalOrganization", &view.education),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_out() {
        let english = Texts::default();
        assert_eq!(date_text("1965-07-31", english), "31 July 1965");
        assert_eq!(date_text("1965-07-01", english), "1 July 1965");
        assert_eq!(date_text("-0428-01-01", english), "428 BC");
        assert_eq!(date_text("1965-07-31", Texts::of("ja")), "1965年7月31日");
        assert_eq!(
            (year_text(-428, english), year_text(1965, english)),
            ("428 BC".into(), "1965".into())
        );
        for unclear in ["1965", "1965-07", "1965-00-00"] {
            assert_eq!(date_text(unclear, english), unclear);
        }
    }
}
