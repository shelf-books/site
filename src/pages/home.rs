use super::{lists::book_row, *};
use crate::views::{CatalogueTag, LanguageView, Options, Sort};
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

const LANGUAGE: &str = "en";
const BOOKS_PER_SHELF: usize = 12;
const FETCHED: u32 = 100;
const SECONDS_PER_YEAR: u64 = 31_556_952;
const SUBJECTS: [&str; 6] =
    ["classics", "fantasy", "mystery", "romance", "science-fiction", "childrens"];

struct Shelf {
    name: String,
    link: String,
    rows: Vec<Row>,
}

#[derive(Default, Template)]
#[template(path = "index.html")]
struct Home {
    texts: Texts,
    popular: Vec<Row>,
    shelves: Vec<Shelf>,
    subjects: Vec<(CatalogueTag, String)>,
    languages: Vec<(LanguageView, String)>,
}

/// Fills shelves with books that no shelf before has.
struct Shelves<'a> {
    snapshot: &'a Snapshot,
    texts: Texts,
    shown: HashSet<String>,
}

impl Shelves<'_> {
    fn fill(&mut self, rows: impl Iterator<Item = Row>) -> Vec<Row> {
        rows.filter(|row| self.shown.insert(row.link.clone()))
            .take(BOOKS_PER_SHELF)
            .collect()
    }

    fn books(&mut self, options: Options) -> Vec<Row> {
        let options = Options {
            language: Some(LANGUAGE),
            cover: Some(true),
            limit: Some(FETCHED),
            ..options
        };
        let found = self.snapshot.search("", options);
        let books = found.map(|page| page.results).unwrap_or_default();
        let texts = self.texts;
        self.fill(books.into_iter().map(|book| book_row(book, texts)))
    }

    fn first_volumes(&mut self) -> Vec<Row> {
        let (snapshot, texts) = (self.snapshot, self.texts);
        let options =
            Options { language: Some(LANGUAGE), cover: Some(true), ..Options::default() };
        let Ok(filter) = snapshot.filter(&options) else { return Vec::new() };
        let first = snapshot.browse(&filter).filter(|&number| {
            let edition = snapshot.books.edition(number);
            edition.series().is_some() && edition.position == 1
        });
        self.fill(first.map(|number| row(snapshot, number, texts)))
    }
}

pub async fn home() -> Response {
    let texts = Texts::default();
    let Some(snapshot) = data::current() else {
        return render(Home::default());
    };
    let mut filled = Shelves { snapshot: &snapshot, texts, shown: HashSet::new() };
    let popular = filled.books(Options::default());

    let last_year = Some(current_year() - 1);
    let mut shelves = vec![
        named(
            texts.get("home_recent"),
            filled.books(Options { year_from: last_year, ..Options::default() }),
        ),
        named(texts.get("home_start_series"), filled.first_volumes()),
        named(
            texts.get("home_highest_rated"),
            filled.books(Options { sort: Some(Sort::Rating), ..Options::default() }),
        ),
    ];
    let english = Options { language: Some(LANGUAGE), ..Options::default() };
    let tags = snapshot.tags(english).unwrap_or_default();
    for slug in SUBJECTS {
        let Some(tag) = tags.iter().find(|tag| tag.slug == slug) else { continue };
        shelves.push(Shelf {
            name: tag.label.clone(),
            link: tag_link(slug, LANGUAGE),
            rows: filled.books(Options { tag: Some(slug), ..Options::default() }),
        });
    }
    shelves.retain(|shelf| !shelf.rows.is_empty());

    let subjects = tags.into_iter().map(|tag| {
        let count = texts.rounded(tag.work_count as usize);
        (tag, count)
    });
    let languages = snapshot.languages().into_iter().map(|language| {
        let count = texts.rounded(language.work_count as usize);
        (language, count)
    });
    cached(render(Home {
        texts,
        popular,
        shelves,
        subjects: subjects.collect(),
        languages: languages.collect(),
    }))
}

fn named(name: &str, rows: Vec<Row>) -> Shelf {
    Shelf { name: name.to_string(), link: String::new(), rows }
}

fn current_year() -> u32 {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    1970 + (passed.as_secs() / SECONDS_PER_YEAR) as u32
}
