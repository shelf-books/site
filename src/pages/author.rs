use super::{book::record_links, *};
use crate::{
    data::Kind,
    edits::{AUTHOR, tag},
    views::{AuthorView, Options},
};

const SERIES_WORKS: usize = 100;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Template)]
#[template(path = "author.html")]
struct AuthorPage {
    name: String,
    books: String,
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

    let series = series(snapshot, &shown, language);
    shown.sort_by_key(|&number| {
        let edition = books.edition(number);
        (edition.year.wrapping_sub(1), edition.language != language)
    });
    let rows = shown[pager.shown.clone()].iter().map(|&number| row(snapshot, number));
    let photo = sized(snapshot.photo_path(id), 192);
    let alternates = books.author_languages(index).map(|language| {
        let code = books.code(language);
        (code.to_string(), format!("/author/{id}/{code}"))
    });
    let page = AuthorPage {
        name: view.name.clone(),
        books: counted(shown.len(), "book"),
        dates: match (view.born, view.died) {
            (None, None) => String::new(),
            (Some(born), None) => format!("Born {born}"),
            (None, Some(died)) => format!("Died {died}"),
            (Some(born), Some(died)) => format!("{born}–{died}"),
        },
        names: view.names.join(" · "),
        bio: view.bio.clone().unwrap_or_default(),
        is_translated: view.translated,
        details: details(snapshot, &view),
        links: record_links(&view.records, &view.links),
        awards: awards(&view),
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

fn series(snapshot: &Snapshot, works: &[u32], language: u8) -> Vec<Item> {
    let mut found: Vec<Item> = Vec::new();
    for &number in works.iter().take(SERIES_WORKS) {
        let Some(series) = snapshot.series_of(snapshot.books.edition(number)) else {
            continue;
        };
        let link = format!("/series/{}/{}", series.id, snapshot.books.code(language));
        if !found.iter().any(|known| known.link == link || known.text == series.name) {
            let text =
                format!("{} ({})", series.name, counted(series.volumes.len(), "book"));
            found.push(Item { text, link });
        }
    }
    found
}

fn details(snapshot: &Snapshot, view: &AuthorView) -> Vec<Detail> {
    let life = |date: &Option<String>, place: &Option<String>| {
        let date = date.as_deref().map(date_text).unwrap_or_default();
        let parts = [date.as_str(), place.as_deref().unwrap_or_default()];
        vec![
            parts
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ]
    };
    let texts = [
        ("Born", life(&view.birth_date, &view.birthplace)),
        ("Died", life(&view.death_date, &view.deathplace)),
        ("Legal name", view.legal_name.clone().into_iter().collect()),
        ("Nationality", view.nationality.clone()),
        ("Writes in", view.writing_languages.clone()),
        ("Movement", view.movements.clone()),
        ("Occupations", view.occupations.clone()),
        ("Education", view.education.clone()),
    ];
    let texts = texts.into_iter().map(|(label, texts)| {
        let texts = texts.into_iter().filter(|text| !text.is_empty());
        let items = texts.map(|text| Item { text, link: String::new() });
        Detail { label, items: items.collect() }
    });
    let influences = view.influences.iter().map(|name| Item {
        text: name.clone(),
        link: author_link(snapshot, name).unwrap_or_default(),
    });
    let influences = Detail { label: "Influences", items: influences.collect() };
    texts.chain([influences]).filter(|detail| !detail.items.is_empty()).collect()
}

fn author_link(snapshot: &Snapshot, name: &str) -> Option<String> {
    let index = snapshot.books.author_of_name(name)?;
    let language = snapshot.books.author_languages(index).next()?;
    let code = snapshot.books.code(language);
    Some(format!("/author/{}/{code}", snapshot.author_number(index)))
}

fn awards(view: &AuthorView) -> Vec<String> {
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
            format!("{} {years}", same[0].0).trim().to_string()
        });
        format!("{name} — {}", summaries.collect::<Vec<_>>().join("; "))
    });
    groups.collect()
}

fn date_text(date: &str) -> String {
    if let Some(year) = date.strip_prefix('-') {
        let year = year.split('-').next().unwrap_or_default();
        return format!("{} BC", year.trim_start_matches('0'));
    }
    let parts: Vec<&str> = date.split('-').collect();
    let [year, month, day] = parts[..] else { return date.to_string() };
    let month =
        month.parse::<usize>().ok().and_then(|month| MONTHS.get(month.wrapping_sub(1)));
    match (month, day.parse()) {
        (Some(month), Ok(1_u8..)) => {
            format!("{} {month} {year}", day.trim_start_matches('0'))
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
        assert_eq!(date_text("1965-07-31"), "31 July 1965");
        assert_eq!(date_text("1965-07-01"), "1 July 1965");
        assert_eq!(date_text("-0428-01-01"), "428 BC");
        for unclear in ["1965", "1965-07", "1965-00-00"] {
            assert_eq!(date_text(unclear), unclear);
        }
    }
}
