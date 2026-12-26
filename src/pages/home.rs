// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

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
const GENRES: [&str; 6] =
    ["classics", "fantasy", "mystery", "romance", "science-fiction", "childrens"];
const PICTURED: [&str; 8] =
    ["fiction", "history", "biography", "science", "art", "nature", "cooking", "travel"];

struct Subject {
    slug: &'static str,
    label: String,
    count: String,
    rows: Vec<Row>,
}

#[derive(Default, Template)]
#[template(path = "index.html")]
struct Home {
    texts: Texts,
    popular: Vec<Row>,
    recent: Vec<Row>,
    series: Vec<Row>,
    rated: Vec<Row>,
    genres: Vec<Subject>,
    pictures: Vec<Subject>,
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
        let first = first_volumes(snapshot, LANGUAGE, FETCHED as usize);
        self.fill(first.into_iter().map(|number| row(snapshot, number, texts)))
    }
}

/// The first books of series, most read first.
pub fn first_volumes(snapshot: &Snapshot, code: &str, count: usize) -> Vec<u32> {
    let options =
        Options { language: Some(code), cover: Some(true), ..Options::default() };
    let Ok(filter) = snapshot.filter(&options) else { return Vec::new() };
    let first = snapshot.browse(&filter).filter(|&number| {
        let edition = snapshot.books.edition(number);
        edition.series().is_some() && edition.position == 1
    });
    first.take(count).collect()
}

pub async fn home() -> Response {
    let texts = Texts::default();
    let Some(snapshot) = data::current() else {
        return render(Home::default());
    };
    let mut filled = Shelves { snapshot: &snapshot, texts, shown: HashSet::new() };
    let popular = filled.books(Options::default());

    let last_year = Some(current_year() - 1);
    let recent = filled.books(Options { year_from: last_year, ..Options::default() });
    let series = filled.first_volumes();
    let rated = filled.books(Options { sort: Some(Sort::Rating), ..Options::default() });

    let english = Options { language: Some(LANGUAGE), ..Options::default() };
    let mut tags = snapshot.tags(english).unwrap_or_default();
    let subject = |slug| {
        let tag = tags.iter().find(|tag| tag.slug == slug)?;
        let count = texts.rounded(tag.work_count as usize);
        Some(Subject { slug, label: tag.label.clone(), count, rows: Vec::new() })
    };
    let pictures = PICTURED.into_iter().filter_map(subject).collect();
    let genres = GENRES.into_iter().filter_map(subject).map(|genre| {
        let tag = Some(genre.slug);
        Subject { rows: filled.books(Options { tag, ..Options::default() }), ..genre }
    });
    let genres = genres.collect();

    tags.sort_by(|left, right| left.label.cmp(&right.label));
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
        recent,
        series,
        rated,
        genres,
        pictures,
        subjects: subjects.collect(),
        languages: languages.collect(),
    }))
}

pub fn current_year() -> u32 {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    1970 + (passed.as_secs() / SECONDS_PER_YEAR) as u32
}
