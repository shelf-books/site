// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use reader::recommend::{Reading, Source, Suggestion, Title, recommend};
use serde::Deserialize;
use std::collections::HashMap;

/// Invented books from the most to the least read, and what readers of some should get.
/// Shelf for Android checks a copy of the same file.
const SHARED: &str = include_str!("recommend.json");

#[derive(Deserialize)]
struct Shared {
    tags: Vec<(String, String)>,
    series: HashMap<String, Vec<u32>>,
    books: Vec<Book>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Book {
    #[serde(flatten)]
    title: Title,
    tags: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    limit: usize,
    readings: Vec<Reading>,
    expected: Vec<Suggestion>,
}

struct Invented<'a> {
    shared: &'a Shared,
    tagged: Vec<Vec<u32>>,
}

impl Source for Invented<'_> {
    fn tags(&self) -> Vec<(&str, &str)> {
        let tags = self.shared.tags.iter();
        tags.map(|(slug, category)| (slug.as_str(), category.as_str())).collect()
    }

    fn tagged(&self, tag: u32) -> &[u32] {
        &self.tagged[tag as usize]
    }

    fn count(&self) -> u32 {
        self.shared.books.len() as u32
    }

    fn at(&self, place: u32) -> Title {
        self.shared.books[place as usize].title.clone()
    }

    fn find(&self, id: u32) -> Option<Title> {
        let book = self.shared.books.iter().find(|book| book.title.id == id)?;
        Some(book.title.clone())
    }

    fn tags_of(&self, id: u32) -> Vec<u32> {
        let has = |list: &Vec<u32>| list.iter().any(|&place| self.at(place).id == id);
        (0..)
            .zip(&self.tagged)
            .filter(|(_, list)| has(list))
            .map(|(tag, _)| tag)
            .collect()
    }

    fn series(&self, id: u32) -> Option<(String, Vec<u32>)> {
        let mut series = self.shared.series.iter();
        let (name, volumes) = series.find(|(_, volumes)| volumes.contains(&id))?;
        Some((name.clone(), volumes.clone()))
    }
}

#[test]
fn readers_get_the_books_of_the_shared_file() {
    let shared: Shared = serde_json::from_str(SHARED).expect("the shared file");
    let tagged = shared.tags.iter().map(|(slug, _)| {
        let places = (0..).zip(&shared.books);
        places
            .filter(|(_, book)| book.tags.contains(slug))
            .map(|(place, _)| place)
            .collect()
    });
    let source = Invented { shared: &shared, tagged: tagged.collect() };
    for case in &shared.cases {
        let found = recommend(&source, &case.readings, case.limit);
        assert_eq!(found, case.expected, "{}", case.name);
        let reversed: Vec<Reading> = case.readings.iter().rev().cloned().collect();
        assert_eq!(recommend(&source, &reversed, case.limit), found, "{}", case.name);
    }
}
