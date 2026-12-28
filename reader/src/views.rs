// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::about::{About, WEBSITE, is_broken};
use crate::edits::{AUTHOR, WORK};
use crate::{Change, Edit, FactKind, Kind, Snapshot};
use books::isbn::{isbn_key, isbn10, isbn13};
use books::search::Query;
use books::words::tokenize;
use books::{
    COVERED, Card, Details, Edition as BookEdition, Language, Person, Printing, THEME,
};
use serde::{Deserialize, Serialize, Serializer};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::ops::RangeInclusive;

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct AuthorRef {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Stats {
    pub readers: u32,
    pub ratings: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
    pub editions: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Book {
    pub id: u32,
    pub language: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    pub authors: Vec<AuthorRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub cover: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Stats>,
    #[serde(skip)]
    pub cover_path: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Text {
    pub language: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Tag {
    pub slug: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CatalogueTag {
    pub slug: String,
    pub label: String,
    pub category: String,
    pub language: String,
    pub work_count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Contributor {
    pub role: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Link {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Award {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Adaptation {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub medium: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RelatedWork {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Record {
    pub source: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SeriesPlace {
    pub id: u32,
    pub name: String,
    pub position: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Edition {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isbn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    pub formats: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narrator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_price: Option<ListPrice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SiteRecord {
    pub kind: &'static str,
    pub site: String,
    pub id: String,
    pub url: String,
    pub fetched: i64,
    pub facts: Vec<facts::Fact>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FactsView {
    pub kind: &'static str,
    pub id: u32,
    pub records: Vec<SiteRecord>,
}

#[derive(Debug, Serialize)]
pub struct SuspectView<'a> {
    pub kind: &'static str,
    pub id: u32,
    pub check: &'a str,
    pub detail: &'a str,
}

#[derive(Debug, Serialize)]
pub struct Suspects<'a> {
    pub checks: BTreeMap<&'a str, usize>,
    pub total: usize,
    pub results: Vec<SuspectView<'a>>,
    #[serde(serialize_with = "as_text", skip_serializing_if = "Option::is_none")]
    pub next: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListPrice {
    pub amount: String,
    pub currency: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Price {
    pub amount: String,
    pub currency: String,
    pub date: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Offer {
    pub store: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<&'static str>,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LanguageTitle {
    pub language: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkView {
    #[serde(flatten)]
    pub book: Book,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<LanguageTitle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<Text>,
    #[serde(skip_serializing_if = "is_false")]
    pub translated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub descriptions: Vec<Text>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_published: Option<i32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series: Option<SeriesPlace>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub translators: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contributors: Vec<Contributor>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub isbns: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub editions: Vec<Edition>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audience: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub narration: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pace: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub characters: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub content_notes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adaptations: Vec<Adaptation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedWork>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub awards: Vec<Award>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buy: Vec<Offer>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Suggestion {
    pub kind: &'static str,
    pub id: u32,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Isbn {
    pub isbn: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isbn10: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SeriesHit {
    pub id: u32,
    pub name: String,
    pub language: String,
    pub volumes: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Volume {
    #[serde(flatten)]
    pub book: Book,
    pub position: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SeriesView {
    pub id: u32,
    pub name: String,
    pub language: String,
    pub works: Vec<Volume>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AuthorHit {
    pub id: u32,
    pub name: String,
    pub work_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub born: Option<i32>,
    #[serde(skip_serializing_if = "is_false")]
    pub photo: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AuthorView {
    pub id: u32,
    pub name: String,
    pub work_count: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub born: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub died: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birth_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub death_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub birthplace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deathplace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub translated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bios: Vec<Text>,
    #[serde(skip_serializing_if = "is_false")]
    pub photo: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<Record>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub nationality: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub occupations: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub education: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub writing_languages: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub influences: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub movements: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub awards: Vec<Award>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LanguageView {
    pub language: String,
    pub name: String,
    pub work_count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Page<T = Book> {
    pub results: Vec<T>,
    pub more: bool,
    #[serde(serialize_with = "as_text", skip_serializing_if = "Option::is_none")]
    pub next: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
}

impl<T> Page<T> {
    fn of(items: impl Iterator<Item = T>, (skipped, limit): (usize, usize)) -> Page<T> {
        let mut items = items.skip(skipped);
        let results = items.by_ref().take(limit).collect();
        let more = items.next().is_some();
        let next = more.then_some((skipped + limit) as u32);
        Page { results, more, next, total: None }
    }

    fn counted(items: Vec<T>, paging: (usize, usize)) -> Page<T> {
        Page { total: Some(items.len()), ..Page::of(items.into_iter(), paging) }
    }

    fn map<U>(self, convert: impl FnMut(T) -> U) -> Page<U> {
        let Page { results, more, next, total } = self;
        Page { results: results.into_iter().map(convert).collect(), more, next, total }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Batch<T> {
    pub results: Vec<T>,
    pub missing: Vec<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub invalid: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IsbnMatch {
    #[serde(flatten)]
    pub isbn: Isbn,
    pub book: Book,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Isbns {
    pub results: Vec<IsbnMatch>,
    pub missing: Vec<Isbn>,
    pub invalid: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Changes {
    pub catalogue: String,
    #[serde(flatten)]
    pub page: Page<Change>,
}

fn as_text<S: Serializer>(next: &Option<u32>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&next.unwrap_or_default())
}

fn is_false(value: &bool) -> bool {
    !value
}

const DEFAULT_LIMIT: usize = 20;
const DEFAULT_SIMILAR: usize = 12;
const DEFAULT_SUGGESTIONS: usize = 8;
pub const MAX_BOOKS: usize = 2500;
const MAX_TAGS: usize = 50;
const SEARCHED: usize = 50;
const SUGGESTED_AUTHORS: usize = 2;
const RANDOM_DEPTH: usize = 1000;
const WELL_RATED: u32 = 50;
const MOST_READ: usize = 25_000;
const COUNTED: usize = 1 << 15;
const LAST_YEAR: u16 = COVERED - 1;
const ALL_YEARS: RangeInclusive<u16> = 0..=LAST_YEAR;
const FIRST_PUBLISHED: &str = "first_published";
const SIMILARITY: f32 = 0.85;
const NON_LATIN: [&str; 14] =
    ["ru", "uk", "bg", "be", "sr", "el", "zh", "ja", "ko", "hi", "te", "ar", "he", "fa"];
const ENGLISH_WORDS: [&str; 12] =
    ["the", "and", "of", "was", "is", "in", "his", "her", "he", "she", "to", "a"];
const SHARED_CATEGORIES: [&str; 2] = ["form", "genre"];
const MIN_SIMILARITY: f32 = 0.2;
const RANK_DAMPING: f64 = 10.0;
const FIRST_LIBRARY_NUMBER: u32 = 500_000_000;
const NO_IMAGE: &str = "none";
const SERIES_HITS: usize = 20;
const STRONG_MATCH: f64 = 0.65;
const OPEN_LIBRARY: &str = "ol";
const CHECKS: [&str; 7] = [
    "birth_dates",
    "death_dates",
    "died_before_born",
    "award_before_publication",
    "original_title_is_series",
    "shared_record",
    "broken_text",
];
pub const ADDED: u32 = 400_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Popular,
    Year,
    Newest,
    Title,
    Rating,
    Random,
}

impl Sort {
    fn is_popular(sort: Option<Sort>) -> bool {
        matches!(sort, None | Some(Sort::Popular))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    pub language: Option<&'a str>,
    pub author: Option<u32>,
    pub tag: Option<&'a str>,
    pub year_from: Option<u32>,
    pub year_to: Option<u32>,
    pub cover: Option<bool>,
    pub sort: Option<Sort>,
    pub limit: Option<u32>,
    pub page: Option<u32>,
    pub cursor: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub struct Error {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn not_found(what: &str) -> Error {
        Error { status: 404, code: "not_found", message: format!("{what} not found") }
    }

    pub fn unavailable(what: &str) -> Error {
        Error { status: 503, code: "unavailable", message: format!("{what} is loading") }
    }

    pub fn invalid(message: impl Into<String>) -> Error {
        Error { status: 400, code: "invalid_parameter", message: message.into() }
    }
}

pub type Answer<T> = Result<T, Error>;

fn limit(options: &Options, default: usize) -> Answer<usize> {
    match options.limit {
        None => Ok(default),
        Some(0) => Err(Error::invalid("limit must be at least 1")),
        Some(limit) => Ok(limit as usize),
    }
}

fn paging(options: &Options) -> Answer<(usize, usize)> {
    let limit = limit(options, DEFAULT_LIMIT)?;
    let skipped = match (options.cursor, options.page) {
        (Some(cursor), _) => cursor as usize,
        (None, Some(0)) => return Err(Error::invalid("page must be at least 1")),
        (None, page) => (page.unwrap_or(1) as usize - 1).saturating_mul(limit),
    };
    Ok((skipped, limit))
}

fn short_paging(options: &Options) -> Answer<(usize, usize)> {
    let (skipped, limit) = paging(options)?;
    match skipped.saturating_add(limit) <= MAX_BOOKS {
        true => Ok((skipped, limit)),
        false => Err(Error::invalid(format!("cursor + limit must be 1-{MAX_BOOKS}"))),
    }
}

pub fn is_open_library(number: u32) -> bool {
    (1..ADDED).contains(&number)
}

pub fn added_number(id: u32) -> Option<u32> {
    (ADDED..FIRST_LIBRARY_NUMBER).contains(&id).then(|| id - ADDED)
}

fn isbn_forms(key: u32) -> Isbn {
    Isbn { isbn: isbn13(key), isbn10: isbn10(key) }
}

fn open_library_number(kind: FactKind, id: &str) -> Option<u32> {
    let suffix = if kind == FactKind::Author { 'A' } else { 'W' };
    let number = id.strip_prefix("OL")?.strip_suffix(suffix)?.parse().ok()?;
    is_open_library(number).then_some(number)
}

fn batch<T>(ids: &[&str], find: impl Fn(u32) -> Option<T>) -> Batch<T> {
    let (mut results, mut missing, mut invalid) = (Vec::new(), Vec::new(), Vec::new());
    for &given in ids {
        let Ok(id) = given.parse() else {
            invalid.push(given.to_string());
            continue;
        };
        match find(id) {
            Some(found) => results.push(found),
            None => missing.push(id),
        }
    }
    Batch { results, missing, invalid }
}

pub fn english_name(code: &str) -> &'static str {
    LANGUAGE_NAMES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or("Other", |(_, name)| name)
}

const LANGUAGE_NAMES: [(&str, &str); 37] = [
    ("en", "English"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("sv", "Swedish"),
    ("pl", "Polish"),
    ("cs", "Czech"),
    ("ko", "Korean"),
    ("fi", "Finnish"),
    ("ja", "Japanese"),
    ("lv", "Latvian"),
    ("lt", "Lithuanian"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("pt", "Portuguese"),
    ("ru", "Russian"),
    ("zh", "Chinese"),
    ("da", "Danish"),
    ("no", "Norwegian"),
    ("hu", "Hungarian"),
    ("uk", "Ukrainian"),
    ("bg", "Bulgarian"),
    ("sr", "Serbian"),
    ("tr", "Turkish"),
    ("ro", "Romanian"),
    ("hr", "Croatian"),
    ("ca", "Catalan"),
    ("el", "Greek"),
    ("ar", "Arabic"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("te", "Telugu"),
    ("ta", "Tamil"),
    ("kn", "Kannada"),
    ("ml", "Malayalam"),
    ("bn", "Bengali"),
];

const FORMATS: [(u8, &str); 6] = [
    (1, "hardcover"),
    (2, "paperback"),
    (4, "ebook"),
    (8, "audiobook"),
    (16, "comic"),
    (32, "mass market"),
];

pub fn formats(bits: u8) -> impl Iterator<Item = &'static str> {
    FORMATS.iter().filter(move |(bit, _)| bits & bit != 0).map(|(_, name)| *name)
}

pub fn record_page(source: &str, id: &str) -> Option<String> {
    let address = match source {
        "ol" if id.ends_with('A') => "openlibrary.org/authors/",
        "ol" => "openlibrary.org/works/",
        "wikidata" => "www.wikidata.org/wiki/",
        "pg" => "www.gutenberg.org/ebooks/",
        "viaf" => "viaf.org/viaf/",
        "gnd" => "d-nb.info/gnd/",
        "isni" => "isni.org/isni/",
        "lc" => "id.loc.gov/authorities/names/",
        "bne" => "datos.bne.es/persona/",
        _ => return None,
    };
    let is_safe = id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    is_safe.then(|| format!("https://{address}{id}"))
}

fn name_key(name: &str) -> String {
    let lower = name.to_lowercase();
    let words = lower.split(|character: char| !character.is_alphanumeric());
    let mut words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.sort_unstable();
    words.join(" ")
}

/// Whether someone is known under another name than the legal one, like `Mark Twain`.
fn is_pen_name(name: &str, legal_name: &str) -> bool {
    let words = tokenize(name);
    let longest = words.iter().max_by_key(|word| word.chars().count());
    let legal_words = tokenize(legal_name);
    !legal_words.is_empty() && longest.is_some_and(|word| !legal_words.contains(word))
}

pub fn aliases(
    name: &str,
    legal_name: &str,
    names: &[String],
    pseudonyms: &[&str],
) -> Vec<String> {
    let mut seen = vec![name_key(name)];
    let names = names.iter().map(|name| (name.as_str(), ""));
    let real_names = pseudonyms.iter().filter_map(|name| name.strip_prefix("for "));
    let is_pen_name =
        real_names.chain([legal_name]).any(|real_name| is_pen_name(name, real_name));
    let mark = if is_pen_name { "" } else { " (pseudonym)" };
    let pseudonyms = pseudonyms.iter().map(|name| {
        let real_name = name.strip_prefix("for ");
        real_name.map_or((*name, mark), |name| (name, ""))
    });
    let mut found = Vec::new();
    for (name, mark) in names.chain(pseudonyms) {
        let is_odd = |character: char| {
            "/\\@\u{fffd}".contains(character) || character.is_ascii_digit()
        };
        let is_squeezed = name.contains(',') && !name.contains(", ");
        let key = name_key(name);
        if is_squeezed || name.contains(is_odd) || key.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        found.push(format!("{name}{mark}"));
    }
    found
}

pub fn slug(text: &str) -> String {
    let lower = text.to_lowercase().replace(['\'', '’'], "");
    let words = lower.split(|character: char| !character.is_alphanumeric());
    words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-")
}

pub fn humanized(text: &str) -> String {
    let words = text.split(['-', '_', ' ']).filter_map(|word| {
        let first = word.chars().next()?;
        Some(format!("{}{}", first.to_uppercase(), &word[first.len_utf8()..]))
    });
    words.collect::<Vec<_>>().join(" ")
}

fn filled(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

fn owned(text: Option<&str>) -> Option<String> {
    text.map(str::to_string)
}

fn known_number(number: u32) -> Option<i32> {
    i32::try_from(number).ok().filter(|&number| number > 0)
}

fn first_year(known: Option<i32>, about: &About) -> Option<i32> {
    let stated = about.first("first_published").and_then(|fact| fact.year);
    known.into_iter().chain(stated).min()
}

/// The year of a date like `1478-02-07` or `-0484`, else the one the catalogue knows.
fn life_year(date: Option<&str>, known: u32) -> Option<i32> {
    let year = date.and_then(|date| {
        let length = if date.starts_with('-') { 5 } else { 4 };
        date.get(..length)?.parse().ok()
    });
    year.or_else(|| known_number(known))
}

fn text(language: &str, text: &str) -> Text {
    Text { language: language.to_string(), text: text.to_string() }
}

fn is_named(wanted: &[String], name: &str) -> bool {
    let name = tokenize(name);
    wanted.iter().all(|word| name.iter().any(|part| part.starts_with(word.as_str())))
}

fn records(identifiers: &[String]) -> Vec<Record> {
    let records = identifiers.iter().filter_map(|identifier| {
        let (source, id) = identifier.split_once(':')?;
        let url = record_page(source, id);
        Some(Record { source: source.to_string(), id: id.to_string(), url })
    });
    records.collect()
}

fn awards(about: &About) -> Vec<Award> {
    let awards = about.all("award").map(|fact| Award {
        name: fact.value.clone(),
        result: filled(&fact.detail),
        year: fact.year,
    });
    awards.collect()
}

fn award_words(name: &str) -> Vec<String> {
    let mut words = tokenize(name.rsplit(" / ").next().unwrap_or_default());
    words.retain(|word| !["the", "award", "awards"].contains(&word.as_str()));
    words
}

/// Whether `full` says all `short` does, as `Locus Award for Best Novel` says `Locus`.
fn says_award(full: &Award, short: &Award) -> bool {
    let name = full.name.split(" (").next().unwrap_or_default();
    let name = name.split(" for ").next().unwrap_or_default();
    let (full_words, short_words) = (award_words(&full.name), award_words(&short.name));
    let is_part = short_words.len() == 1 && full_words.contains(&short_words[0]);
    let is_same = award_words(name) == short_words;
    let is_list = full.result.as_deref() == Some("listed");
    let is_win = full.result.as_deref() == Some("won") && full.name == short.name;
    (is_part || is_same)
        && (short.year.is_none() || full.year == short.year)
        && (is_list || is_win || full.result == short.result)
}

fn without_repeated(awards: Vec<Award>) -> Vec<Award> {
    let mut kept: Vec<Award> = Vec::new();
    for award in awards {
        if kept.iter().any(|known| says_award(known, &award)) {
            continue;
        }
        kept.retain(|known| !says_award(&award, known));
        kept.push(award);
    }
    kept
}

fn awards_since(about: &About, earliest: Option<i32>) -> Vec<Award> {
    let is_possible =
        |award: &Award| award.year.zip(earliest).is_none_or(|(won, out)| won >= out);
    without_repeated(awards(about).into_iter().filter(is_possible).collect())
}

fn is_series_name(title: &str, series: Option<&SeriesPlace>) -> bool {
    series.is_some_and(|series| series.name.eq_ignore_ascii_case(title.trim()))
}

/// The records of book websites the facts come from, then the websites they name.
fn links(about: &About) -> Vec<Link> {
    let link = |(label, url): (&str, &str)| Link { label: label.into(), url: url.into() };
    let sources = about.sources().filter(|(site, _)| !site.starts_with("shop-"));
    let sources = sources.map(|(site, url)| match site {
        "awards" => link((host(url), url)),
        site => link((site_name(site), url)),
    });
    let websites = about.links().map(|(label, url)| match label {
        WEBSITE => link((host(url), url)),
        label => link((label, url)),
    });
    sources.chain(websites).collect()
}

/// The bookstores for a language, found by the latest printing in it, on paper if any.
fn offers(rows: &[facts::Row], editions: &[Edition], code: &str) -> Vec<Offer> {
    let printed = editions.iter().filter(|edition| {
        edition.isbn.is_some() && edition.language.as_deref().unwrap_or(code) == code
    });
    let is_paper = |edition: &Edition| {
        !edition.formats.iter().any(|format| ["audiobook", "ebook"].contains(&&**format))
    };
    let latest = printed.max_by_key(|edition| (is_paper(edition), edition.year));
    let Some(isbn) = latest.and_then(|edition| edition.isbn.as_deref()) else {
        return Vec::new();
    };
    let stores = facts::shops::links(isbn, code).into_iter().map(|(shop, link)| {
        let seen = rows.iter().find(|row| row.site == shop.site);
        Offer {
            store: shop.label.to_string(),
            country: Some(shop.country).filter(|country| !country.is_empty()),
            url: seen.map_or(link, |row| row.url.clone()),
            price: seen.and_then(offered_price),
        }
    });
    stores.collect()
}

fn offered_price(row: &facts::Row) -> Option<Price> {
    let price = row.facts.iter().find(|fact| fact.field == "price")?;
    let date = crate::edits::date(row.fetched.try_into().ok()?);
    let (amount, currency) = (price.value.clone(), price.detail.clone());
    (currency.len() == 3).then_some(Price { amount, currency, date })
}

fn host(url: &str) -> &str {
    let host = url.split('/').nth(2).unwrap_or(url);
    host.strip_prefix("www.").unwrap_or(host)
}

pub fn site_name(site: &str) -> &str {
    match site {
        "ol" => "Open Library",
        "wikidata" => "Wikidata",
        "pg" => "Project Gutenberg",
        "viaf" => "VIAF",
        "gnd" => "GND",
        "isni" => "ISNI",
        "lc" => "Library of Congress",
        "bne" => "BNE",
        "archive" => "Internet Archive",
        "babelio" => "Babelio",
        "bedetheque" => "Bédéthèque",
        "bookbrainz" => "BookBrainz",
        "databazeknih" => "Databáze knih",
        "douban" => "Douban",
        "fancyclopedia" => "Fancyclopedia",
        "fantlab" => "FantLab",
        "goodreads" | "goodreads-editions" | "goodreads-series" => "Goodreads",
        "hardcover" => "Hardcover",
        "isfdb" | "isfdb-series" => "ISFDB",
        "literatura-lv" => "Literatura.lv",
        "livelib" => "LiveLib",
        "lubimyczytac" => "Lubimyczytać",
        "moly" => "Moly",
        "noosfere" => "nooSFere",
        "runeberg" => "Project Runeberg",
        "senscritique" => "SensCritique",
        "sfadb" => "SFADB",
        "sfe" => "SF Encyclopedia",
        "storygraph" => "StoryGraph",
        site => site,
    }
}

fn texts(known: &[(String, String)], about: &About, field: &str) -> Vec<Text> {
    let mut texts: Vec<Text> = Vec::new();
    for (language, known) in known {
        if !texts.iter().any(|shown| shown.language == *language) {
            texts.push(text(language, known));
        }
    }
    for fact in about.all(field) {
        let code =
            if field == "title_translation" { &fact.detail } else { &fact.language };
        if !code.is_empty() && !texts.iter().any(|known| known.language == *code) {
            texts.push(text(code, &fact.value));
        }
    }
    texts
}

fn printing(printing: Printing, code: &str) -> Edition {
    let language = filled(printing.language);
    let spoken = language.as_deref().unwrap_or(code);
    let price = books::price::Price::read(printing.price, spoken, printing.year);
    Edition {
        isbn: filled(printing.isbn),
        year: known_number(printing.year),
        publisher: filled(printing.publisher),
        formats: formats(printing.formats).map(str::to_string).collect(),
        language,
        list_price: price.map(|price| ListPrice {
            amount: price.amount,
            currency: price.currency.to_string(),
        }),
        cover: (printing.cover > 0).then_some(printing.cover),
        identifier: filled(printing.identifier),
        ..Edition::default()
    }
}

const FORMAT_WORDS: [(&str, &[&str]); 5] = [
    ("audiobook", &["audio", "audiobook", "audible"]),
    ("ebook", &["ebook", "kindle", "epub"]),
    ("mass market", &["mass", "pocket", "pb"]),
    ("hardcover", &["hardcover", "hc", "library", "board"]),
    ("paperback", &["paperback", "softcover", "tp"]),
];

/// `Reprint, Paperback` and the `tp` of ISFDB as `paperback`.
fn stated_format(text: &str) -> Option<&'static str> {
    let words = tokenize(text.split('?').next().unwrap_or_default());
    let is_stated = |word: &&str| words.iter().any(|stated| stated == word);
    let found = FORMAT_WORDS.iter().find(|(_, known)| known.iter().any(is_stated));
    found.map(|(format, _)| *format)
}

/// Adds what book websites state about the editions, and the editions the catalogue does
/// not know, only those in the given language if there is one and none older than the
/// book, whose records are of another one.
fn complete(
    editions: &mut Vec<Edition>,
    rows: &[facts::Row],
    code: Option<&str>,
    first: Option<i32>,
    is_own: impl Fn(&str) -> bool,
) {
    let facts = rows.iter().flat_map(|row| &row.facts);
    for fact in facts.filter(|fact| fact.field == "edition") {
        let stated = facts::Edition::parse(&fact.value, &fact.detail);
        let is_stated = |edition: &Edition| edition.isbn.as_ref() == Some(&fact.value);
        let known = editions.iter().position(is_stated);
        let is_wanted = code.is_none_or(|code| stated.language == code);
        let year = stated.published.get(..4).and_then(|year| year.parse().ok());
        let year = year.filter(|&year: &i32| year > 0);
        let is_older = year.zip(first).is_some_and(|(year, first)| year < first);
        if known.is_none() && (is_older || !is_wanted || !is_own(&fact.value)) {
            continue;
        }
        let place = known.unwrap_or_else(|| {
            let (isbn, language) = (filled(&fact.value), filled(&stated.language));
            editions.push(Edition { isbn, language, ..Edition::default() });
            editions.len() - 1
        });
        let edition = &mut editions[place];
        edition.year = edition.year.or(year.filter(|_| !is_older));
        if edition.formats.is_empty() {
            edition.formats =
                stated_format(&stated.format).map(String::from).into_iter().collect();
        }
        edition.pages = edition.pages.or(stated.pages.parse().ok());
        let publisher = filled(&stated.publisher).filter(|name| !is_broken(name));
        edition.publisher = edition.publisher.take().or(publisher);
    }
}

fn site_record(row: facts::Row) -> SiteRecord {
    SiteRecord {
        kind: fact_kind_name(row.kind),
        site: row.site,
        id: row.id,
        url: row.url,
        fetched: row.fetched,
        facts: row.facts,
    }
}

pub fn fact_kind_name(kind: FactKind) -> &'static str {
    match kind {
        FactKind::Book => "work",
        FactKind::Author => "author",
        FactKind::Series => "series",
    }
}

pub fn fact_kind(name: &str) -> Option<FactKind> {
    FactKind::ALL.into_iter().find(|&kind| fact_kind_name(kind) == name)
}

fn edit_edition(edition: &mut Edition, field: &str, value: &str) {
    let value = value.to_string();
    match field {
        "isbn" => edition.isbn = Some(value),
        "year" => edition.year = value.parse().ok(),
        "publisher" => edition.publisher = Some(value),
        "format" => edition.formats = vec![value.to_lowercase()],
        "pages" => edition.pages = value.parse().ok(),
        "language" => edition.language = Some(value),
        "translator" => edition.translator = Some(value),
        "narrator" => edition.narrator = Some(value),
        _ => {}
    }
}

fn fill(details: &mut Details, other: Details) {
    let add = |known: &mut Vec<(String, String)>, more: Vec<(String, String)>| {
        for (language, text) in more {
            if !known.iter().any(|(known, _)| *known == language) {
                known.push((language, text));
            }
        }
    };
    add(&mut details.descriptions, other.descriptions);
    add(&mut details.titles, other.titles);
    for identifier in other.identifiers {
        if !details.identifiers.contains(&identifier) {
            details.identifiers.push(identifier);
        }
    }
    for (role, name) in other.contributors {
        let mut names = details.contributors.iter().map(|(_, known)| known);
        let known =
            names.any(|known| known.starts_with(&name) || is_same_name(known, &name));
        if role != "translator" && !known {
            details.contributors.push((role, name));
        }
    }
    if details.original_title.is_empty() {
        details.original_title = other.original_title;
    }
}

pub struct SeriesOf<'a> {
    pub name: &'a str,
    pub id: u32,
    pub position: u32,
    pub volumes: Vec<(u32, u32)>,
}

/// Numbers of tags in one language
struct TagFilter {
    wanted: Vec<u32>,
    unwanted: Vec<u32>,
}

/// Whether a list of places has one. The places asked for must ascend.
fn reaches(list: &mut &[u32], place: u32) -> bool {
    while let [first, rest @ ..] = *list
        && *first < place
    {
        *list = rest;
    }
    list.first() == Some(&place)
}

pub struct Filter {
    pub language: Option<u8>,
    author: Option<Option<u32>>,
    author_groups: Vec<u32>,
    tags: Option<Vec<Option<TagFilter>>>,
    years: RangeInclusive<u16>,
    cover: Option<bool>,
    included: Vec<u32>,
    excluded: Vec<u32>,
}

type Numbers<'a> = Box<dyn Iterator<Item = u32> + 'a>;

impl Snapshot {
    pub fn wanted_language(&self, options: &Options) -> Answer<Option<u8>> {
        let Some(code) = options.language.filter(|code| !code.is_empty()) else {
            return Ok(None);
        };
        self.books.language(code).map(Some).ok_or_else(|| {
            let known = self.books.languages.iter().map(|known| known.code.as_str());
            let known = known.collect::<Vec<_>>().join(", ");
            Error::invalid(format!("language must be one of {known}"))
        })
    }

    pub fn filter(&self, options: &Options) -> Answer<Filter> {
        let books = &self.books;
        if let (Some(from), Some(to)) = (options.year_from, options.year_to)
            && from > to
        {
            return Err(Error::invalid("year_from must not be after year_to"));
        }
        let year = |year: u32| year.min(LAST_YEAR.into()) as u16;
        let years = match (options.year_from, options.year_to) {
            (None, None) => ALL_YEARS,
            (from, to) => year(from.unwrap_or(0).max(1))..=to.map_or(LAST_YEAR, year),
        };
        let author = options.author.map(|id| books.author_of_number(id));
        let groups = author.flatten().map(|author| books.author_works(author));
        let mut author_groups = groups.unwrap_or_default().to_vec();
        author_groups.sort_unstable();
        let (included, excluded) = self.moved_by_edits(&years, options.cover);
        Ok(Filter {
            language: self.wanted_language(options)?,
            author,
            author_groups,
            tags: self.tag_filters(options.tag.unwrap_or_default())?,
            years,
            cover: options.cover,
            included,
            excluded,
        })
    }

    /// For each language the tags of a list like `fantasy,-romance`, or nothing if it lacks
    /// a wanted one.
    fn tag_filters(&self, slugs: &str) -> Answer<Option<Vec<Option<TagFilter>>>> {
        let slugs = slugs.split(',').map(str::trim).filter(|slug| !slug.is_empty());
        let slugs: Vec<&str> = slugs.collect();
        if slugs.is_empty() {
            return Ok(None);
        }
        if slugs.len() > MAX_TAGS {
            return Err(Error::invalid(format!("tag takes 1-{MAX_TAGS} slugs")));
        }
        let is_unknown = |slug: &&&str| {
            let slug = slug.strip_prefix('-').unwrap_or(slug);
            let mut tags = self.books.languages.iter().flat_map(|known| &known.tags);
            !tags.any(|tag| tag.slug == slug)
        };
        if let Some(unknown) = slugs.iter().find(is_unknown) {
            let message = format!("tag {unknown} does not exist, see /api/v1/tags");
            return Err(Error::invalid(message));
        }
        let in_language = |language: &Language| {
            let mut numbers = TagFilter { wanted: Vec::new(), unwanted: Vec::new() };
            for slug in &slugs {
                let unwanted = slug.strip_prefix('-');
                let slug = unwanted.unwrap_or(slug);
                let number = language.tags.iter().position(|tag| tag.slug == slug);
                let number = number.map(|number| number as u32);
                match unwanted {
                    Some(_) => numbers.unwanted.extend(number),
                    None => numbers.wanted.push(number?),
                }
            }
            Some(numbers)
        };
        Ok(Some(self.books.languages.iter().map(in_language).collect()))
    }

    /// Editions whose edited year is in the range while the catalogue's is not, and
    /// the other way round.
    fn moved_by_edits(
        &self,
        years: &RangeInclusive<u16>,
        cover: Option<bool>,
    ) -> (Vec<u32>, Vec<u32>) {
        if *years == ALL_YEARS {
            return Default::default();
        }
        let works = self.edits.works_with(FIRST_PUBLISHED).into_iter();
        let groups = works.filter_map(|id| self.books.group(id));
        let editions = groups.flat_map(|group| self.books.members(group)).copied();
        let moved = editions.filter(|&number| {
            let edition = self.books.edition(number);
            cover.is_none_or(|wanted| edition.has_cover() == wanted)
                && years.contains(&edition.year) != years.contains(&self.year(edition))
        });
        moved.partition(|&number| !years.contains(&self.books.edition(number).year))
    }

    pub fn year(&self, edition: &BookEdition) -> u16 {
        let edited = self.edited(Kind::Work, self.id(edition), FIRST_PUBLISHED, "");
        edited.map_or(edition.year, |year| year.parse().unwrap_or(0))
    }

    pub fn accepts(&self, filter: &Filter, number: u32) -> bool {
        let edition = self.books.edition(number);
        let tags = filter.tags.as_ref().map(|tags| &tags[usize::from(edition.language)]);
        let is_possible = filter.language.is_none_or(|wanted| edition.language == wanted)
            && filter.cover.is_none_or(|wanted| edition.has_cover() == wanted)
            && (filter.years == ALL_YEARS || filter.years.contains(&self.year(edition)))
            && !matches!(tags, Some(None))
            && filter.author.is_none_or(|_| {
                filter.author_groups.binary_search(&edition.group).is_ok()
            });
        let (tags, author) = (tags.and_then(Option::as_ref), filter.author.flatten());
        if !is_possible || tags.is_none() && author.is_none() {
            return is_possible;
        }
        let card = self.books.card(edition);
        let has_author = |wanted| {
            card.credits.iter().any(|&credit| self.books.credit_author(credit) == wanted)
        };
        let has_tag = |&tag: &u32| match self.language_of(edition).tag(tag) {
            Some(theme) if theme.category == THEME => self.books.is_tagged(number, theme),
            _ => card.tags.iter().any(|&known| u32::from(known) == tag),
        };
        author.is_none_or(has_author)
            && tags.is_none_or(|tags| {
                tags.wanted.iter().all(has_tag) && !tags.unwanted.iter().any(has_tag)
            })
    }

    fn year_check(filter: &Filter) -> impl Fn(u16) -> bool {
        let (mask, wanted) = match filter.cover {
            None => (0, 0),
            Some(false) => (COVERED, 0),
            Some(true) => (COVERED, COVERED),
        };
        let (from, to) = (*filter.years.start(), *filter.years.end());
        move |marked| {
            let year = marked & !COVERED;
            (marked & mask == wanted) & (from <= year) & (year <= to)
        }
    }

    fn tagged(&self, language: u8, tag: u32) -> &[u32] {
        let tag = self.books.languages[usize::from(language)].tag(tag);
        tag.map_or(&[], |tag| self.books.tagged(tag))
    }

    /// Ascending places in the list of a language of the books its tags let through.
    fn places<'a>(&'a self, language: u8, tags: &TagFilter) -> Numbers<'a> {
        let lists = |tags: &[u32]| -> Vec<&'a [u32]> {
            tags.iter().map(|&tag| self.tagged(language, tag)).collect()
        };
        let (mut wanted, mut unwanted) = (lists(&tags.wanted), lists(&tags.unwanted));
        wanted.sort_by_key(|list| Reverse(list.len()));
        let candidates: Numbers = match wanted.pop() {
            Some(rarest) => Box::new(rarest.iter().copied()),
            None => Box::new(0..self.books.listed(language).len() as u32),
        };
        Box::new(candidates.filter(move |&place| {
            wanted.iter_mut().all(|list| reaches(list, place))
                && !unwanted.iter_mut().any(|list| reaches(list, place))
        }))
    }

    fn listed<'a>(
        &'a self,
        filter: &'a Filter,
        language: u8,
        depth: usize,
    ) -> Numbers<'a> {
        let (listed, years) = (self.books.listed(language), self.books.years(language));
        let has_year = Snapshot::year_check(filter);
        let is_accepted = move |number: u32, year: u16| {
            let is_listed = has_year(year) && !filter.excluded.contains(&number);
            is_listed || filter.included.contains(&number)
        };
        let Some(tags) = &filter.tags else {
            let all = listed.iter().zip(years).take(depth);
            let all = all.filter(move |&(&number, &year)| is_accepted(number, year));
            return Box::new(all.map(|(&number, _)| number));
        };
        let Some(tags) = &tags[usize::from(language)] else {
            return Box::new(std::iter::empty());
        };
        let places = self.places(language, tags).map(|place| place as usize);
        let places = places.take_while(move |&place| place < depth);
        let places =
            places.filter(move |&place| is_accepted(listed[place], years[place]));
        Box::new(places.map(|place| listed[place]))
    }

    pub fn count(&self, filter: &Filter, language: u8) -> usize {
        if filter.author.is_some() {
            return self.browse(filter).count();
        }
        if !filter.included.is_empty() || !filter.excluded.is_empty() {
            return self.listed(filter, language, usize::MAX).count();
        }
        let years = self.books.years(language);
        let tags = filter.tags.as_ref().map(|tags| &tags[usize::from(language)]);
        let tagged = match tags {
            None => None,
            Some(Some(TagFilter { wanted, unwanted }))
                if wanted.len() == 1 && unwanted.is_empty() =>
            {
                Some(self.tagged(language, wanted[0]))
            }
            Some(_) => return self.listed(filter, language, usize::MAX).count(),
        };
        if filter.cover.is_none() && filter.years == ALL_YEARS {
            return tagged.map_or(years.len(), <[u32]>::len);
        }
        let is_accepted = Snapshot::year_check(filter);
        let count = |years: &[u16]| {
            let accepted = years.iter().map(|&year| u16::from(is_accepted(year)));
            usize::from(accepted.sum::<u16>())
        };
        match tagged {
            None => years.chunks(COUNTED).map(count).sum(),
            Some(tagged) => {
                tagged.iter().filter(|&&place| is_accepted(years[place as usize])).count()
            }
        }
    }

    pub fn browse<'a>(&'a self, filter: &'a Filter) -> Numbers<'a> {
        let books = &self.books;
        if let Some(author) = filter.author {
            let works =
                author.map(|author| self.author_editions(author, filter.language));
            let works = works.unwrap_or_default().into_iter();
            return Box::new(works.filter(|&number| self.accepts(filter, number)));
        }
        if let Some(language) = filter.language {
            return self.listed(filter, language, usize::MAX);
        }
        let mut seen = HashSet::new();
        let languages = 0..books.languages.len() as u8;
        let found =
            languages.flat_map(|language| self.listed(filter, language, MOST_READ));
        Box::new(found.filter(move |&number| seen.insert(books.edition(number).group)))
    }
}

impl Snapshot {
    pub fn id(&self, edition: &BookEdition) -> u32 {
        self.books.id(edition.group)
    }

    fn language_of(&self, edition: &BookEdition) -> &Language {
        &self.books.languages[usize::from(edition.language)]
    }

    pub fn code(&self, edition: &BookEdition) -> &str {
        self.books.code(edition.language)
    }

    pub fn card(&self, number: u32) -> (&BookEdition, Card<'_>) {
        let edition = self.books.edition(number);
        let card = self.books.card(edition);
        match self.edited(Kind::Work, self.id(edition), "title", self.code(edition)) {
            Some(title) => (edition, Card { title, subtitle: "", ..card }),
            None => (edition, card),
        }
    }

    pub fn author_number(&self, index: u32) -> u32 {
        self.books.author(index).number
    }

    pub fn author_name(&self, index: u32, language: Option<u8>) -> &str {
        let code = language.map_or("", |language| self.books.code(language));
        let edited = self.edited(Kind::Author, self.author_number(index), "name", code);
        edited.unwrap_or_else(|| self.books.author_name(index, language))
    }

    pub fn authors(&self, edition: &BookEdition, card: &Card) -> Vec<(u32, &str)> {
        let id = self.id(edition);
        let mut authors: Vec<(u32, &str)> = Vec::with_capacity(card.credits.len());
        for &credit in &card.credits {
            let author = self.books.credit_author(credit);
            let name = self.books.credit_name(credit);
            let is_removed = self.removes(Kind::Work, id, "author", "", name);
            if !is_removed && !authors.iter().any(|(known, _)| *known == author) {
                authors.push((author, name));
            }
        }
        authors
    }

    pub fn cover_path(&self, edition: &BookEdition) -> Option<String> {
        let code = self.code(edition);
        if let Some(image) = self.edited(Kind::Work, self.id(edition), "cover", code) {
            return (image != NO_IMAGE).then(|| format!("/i/{image}"));
        }
        edition.has_cover().then(|| format!("/book/{}/{code}", edition.work))
    }

    pub fn photo_path(&self, number: u32) -> Option<String> {
        if let Some(image) = self.edited(Kind::Author, number, "photo", "") {
            return (image != NO_IMAGE).then(|| format!("/i/{image}"));
        }
        is_open_library(number).then(|| format!("/author/{number}"))
    }

    pub fn book(&self, number: u32) -> Book {
        if let Some(added) = added_number(number) {
            return self.added_book(added);
        }
        let (edition, card) = self.card(number);
        let authors = self.authors(edition, &card).into_iter().map(|(index, name)| {
            AuthorRef { id: self.author_number(index), name: name.to_string() }
        });
        let cover_path = self.cover_path(edition);
        let id = self.id(edition);
        let edited = self.edited(Kind::Work, id, "first_published", "");
        let year = edited.and_then(|year| year.parse().ok());
        Book {
            id,
            language: self.code(edition).to_string(),
            title: card.title.to_string(),
            subtitle: filled(card.subtitle),
            authors: authors.collect(),
            year: year.or(known_number(edition.year.into())),
            cover: cover_path.is_some(),
            stats: (edition.readers > 0).then(|| Stats {
                readers: edition.readers,
                ratings: edition.ratings,
                rating: (edition.ratings > 0).then(|| edition.rating()),
                editions: edition.editions().into(),
            }),
            cover_path,
        }
    }

    fn added_values(&self, number: u32, field: &str) -> impl Iterator<Item = &str> {
        let edits = self.edits(Kind::New, number);
        let fitting = edits.filter(move |edit| edit.field == field && !edit.removed);
        fitting.map(|edit| edit.value.as_str())
    }

    pub fn added_book(&self, number: u32) -> Book {
        let first = |field| self.added_values(number, field).next().unwrap_or_default();
        let authors = self.added_values(number, "author").map(|name| AuthorRef {
            id: self
                .books
                .author_of_name(name)
                .map_or(0, |index| self.author_number(index)),
            name: name.to_string(),
        });
        let (id, language) = (ADDED + number, first("language"));
        let has_cover = !first("cover").is_empty();
        Book {
            id,
            language: language.to_string(),
            title: first("title").to_string(),
            authors: authors.collect(),
            year: first("first_published").parse().ok(),
            cover: has_cover,
            cover_path: has_cover.then(|| format!("/book/{id}/{language}")),
            ..Book::default()
        }
    }

    fn added_work(&self, number: u32, options: &Options) -> Answer<WorkView> {
        let wanted = self.wanted_language(options)?;
        let is_known = self.edits.new_books().contains(&number);
        let book = self.added_book(number);
        let code = book.language.as_str();
        if !is_known || wanted.is_some_and(|wanted| self.books.code(wanted) != code) {
            return Err(Error::not_found("Work"));
        }
        let first = |field| self.added_values(number, field).next();
        let all = |field| self.added_values(number, field).map(str::to_string).collect();
        let pages = first("page_count").and_then(|pages| pages.parse().ok());
        let isbns: Vec<String> = all("isbn");
        let edition = Edition {
            isbn: isbns.first().cloned(),
            year: book.year,
            publisher: owned(first("publisher")),
            pages,
            language: filled(code),
            ..Edition::default()
        };
        let others = isbns.iter().skip(1).map(|isbn| Edition {
            isbn: Some(isbn.clone()),
            language: filled(code),
            ..Edition::default()
        });
        let editions = std::iter::once(edition).chain(others).collect();
        let tags = self.added_values(number, "tag");
        let tags = tags.map(|tag| Tag { slug: slug(tag), label: humanized(tag) });
        let title = LanguageTitle { language: code.into(), title: book.title.clone() };
        Ok(WorkView {
            languages: vec![title],
            description: first("summary").map(|summary| text(code, summary)),
            original_title: owned(first("original_title")),
            tags: tags.collect(),
            translators: all("translator"),
            editions,
            isbns,
            pages,
            book,
            ..WorkView::default()
        })
    }

    fn accepts_added(&self, filter: &Filter, book: &Book) -> bool {
        let year = book.year.map_or(0, |year| year as u16);
        filter.language.is_none_or(|language| self.books.code(language) == book.language)
            && filter.cover.is_none_or(|wanted| book.cover == wanted)
            && filter.years.contains(&year)
            && filter.author.is_none()
            && filter.tags.as_ref().is_none_or(|tags| {
                let language = self.books.language(&book.language);
                let tags =
                    language.and_then(|language| tags[usize::from(language)].as_ref());
                tags.is_some_and(|tags| tags.wanted.is_empty())
            })
    }

    fn found_added(&self, query: &str, accepts: impl Fn(&Book) -> bool) -> [Vec<u32>; 2] {
        let wanted = tokenize(query);
        let mut found = [Vec::new(), Vec::new()];
        let Some((last, others)) = wanted.split_last() else {
            return found;
        };
        for number in self.edits.new_books() {
            let book = self.added_book(number);
            let title = tokenize(&book.title);
            let names = book.authors.iter().flat_map(|author| tokenize(&author.name));
            let known: Vec<String> = title.iter().cloned().chain(names).collect();
            let has_words = known.iter().any(|word| word.starts_with(last.as_str()))
                && others.iter().all(|word| known.contains(word));
            if !has_words || !accepts(&book) {
                continue;
            }
            let is_whole =
                !title.is_empty() && title.iter().all(|word| wanted.contains(word));
            found[usize::from(!is_whole)].push(ADDED + number);
        }
        found
    }

    fn list(&self, numbers: &[u32]) -> Vec<Book> {
        numbers.iter().map(|&number| self.book(number)).collect()
    }

    fn page(&self, numbers: impl Iterator<Item = u32>, paging: (usize, usize)) -> Page {
        Page::of(numbers, paging).map(|number| self.book(number))
    }

    fn sort(&self, numbers: &mut [u32], sort: Option<Sort>) {
        let edition = |number: &u32| self.books.edition(*number);
        let rating = |number: &u32| {
            let edition = edition(number);
            (edition.ratings >= WELL_RATED).then(|| (edition.rating() * 100.0) as u32)
        };
        let title = |number: &u32| self.card(*number).1.title.to_lowercase();
        match sort {
            None | Some(Sort::Popular) => {}
            Some(Sort::Year) => numbers
                .sort_by_cached_key(|number| self.year(edition(number)).wrapping_sub(1)),
            Some(Sort::Newest) => {
                numbers.sort_by_cached_key(|number| Reverse(self.year(edition(number))))
            }
            Some(Sort::Rating) => numbers.sort_by_key(|number| Reverse(rating(number))),
            Some(Sort::Title) => numbers.sort_by_cached_key(title),
            Some(Sort::Random) => {
                let order = RandomState::new();
                numbers.sort_by_cached_key(|number| order.hash_one(number));
            }
        }
    }

    fn chosen(&self, id: u32, options: &Options) -> Answer<u32> {
        let language = self.wanted_language(options)?;
        let group = self.books.group(id);
        let number = group.and_then(|group| match language {
            Some(language) => self.books.member(group, language),
            None => Some(self.books.shown(group, None)),
        });
        number.ok_or_else(|| Error::not_found("Work"))
    }

    pub fn author_index(&self, id: u32) -> Answer<u32> {
        self.books.author_of_number(id).ok_or_else(|| Error::not_found("Author"))
    }

    pub fn current_work(&self, id: u32) -> Option<u32> {
        if let Some(added) = added_number(id) {
            return self.edits.new_books().contains(&added).then_some(id);
        }
        let group = self.books.group(id)?;
        let current = self.books.id(group);
        Some(self.edits.merged_into(Kind::Work, current).unwrap_or(current))
    }

    pub fn current_author(&self, id: u32) -> Option<u32> {
        let index = self.books.author_of_number(id)?;
        let number = self.author_number(index);
        self.edits.merged_into(Kind::Author, number).filter(|&merged| merged != id)
    }

    pub fn current_series(&self, id: u32) -> Option<u32> {
        let group = self.books.group(id)?;
        Some(self.books.id(group))
    }

    pub fn work_about(&self, id: u32) -> About {
        let edits = || self.edits(Kind::Work, id);
        About::of_work(&self.crawled(FactKind::Book, id), edits()).edited(WORK, edits())
    }

    pub fn author_about(&self, number: u32) -> About {
        let edits = || self.edits(Kind::Author, number);
        let index = self.books.author_of_number(number);
        let born = index.and_then(|index| known_number(self.books.author(index).born));
        let crawled = self.crawled(FactKind::Author, number);
        About::of_author(&crawled, born, edits()).edited(AUTHOR, edits())
    }

    pub fn details(&self, number: u32) -> Details {
        let mut details = self.books.details(number);
        let group = self.books.edition(number).group;
        for &other in self.books.members(group).iter().filter(|&&other| other != number) {
            fill(&mut details, self.books.details(other));
        }
        details
    }

    pub fn description<'a>(
        &'a self,
        edition: &BookEdition,
        details: &'a Details,
    ) -> (&'a str, bool) {
        let (id, code) = (self.id(edition), self.code(edition));
        if let Some(text) = self.edited(Kind::Work, id, "summary", code) {
            return (text, false);
        }
        let own = details.description.as_str();
        let written = details.descriptions.iter().find(|(known, _)| known == code);
        let (text, is_translated) = match own.is_empty() {
            false => (own, details.translated),
            true => (written.map_or("", |(_, text)| text.as_str()), false),
        };
        match self.removes(Kind::Work, id, "summary", code, text) {
            true => ("", false),
            false => (text, is_translated),
        }
    }

    pub fn bio(&self, number: u32, person: &Person, code: &str) -> (String, bool) {
        if let Some(bio) = self.edited(Kind::Author, number, "bio", code) {
            return (bio.to_string(), false);
        }
        let translated = person.translated_bios.iter().find(|(known, _)| known == code);
        let (bio, is_translated) = match translated {
            Some((_, bio)) => (bio.as_str(), true),
            None => (person.bio.as_str(), false),
        };
        let bio = in_language(bio, code).replace("**", "");
        match self.removes(Kind::Author, number, "bio", code, &bio) {
            true => (String::new(), false),
            false => (bio, is_translated),
        }
    }

    fn other_bios(
        &self,
        number: u32,
        person: &Person,
        shown: &str,
        shown_bio: &str,
    ) -> Vec<Text> {
        let translated = person.translated_bios.iter().map(|(code, _)| code.as_str());
        let own = Some(person.bio_language.as_str());
        let mut codes: Vec<&str> = own.into_iter().chain(translated).collect();
        codes.sort_unstable();
        codes.dedup();
        codes.retain(|&code| !code.is_empty() && code != shown);
        let bios = codes.into_iter().map(|code| {
            let (bio, _) = self.bio(number, person, code);
            text(code, &bio)
        });
        bios.filter(|bio| !bio.text.is_empty() && bio.text != shown_bio).collect()
    }

    pub fn author_editions(&self, author: u32, wanted: Option<u8>) -> Vec<u32> {
        let works = self.books.author_works(author).iter();
        let shown = works.map(|&group| self.books.shown(group, wanted));
        let is_wanted = |number: &u32| {
            wanted.is_none_or(|language| self.books.edition(*number).language == language)
        };
        let (mut first, rest): (Vec<u32>, Vec<u32>) = shown.partition(is_wanted);
        first.extend(rest);
        first
    }

    pub fn series_name(&self, series: u32, language: u8) -> &str {
        let first = self.books.id(self.books.volumes(series)[0][1]);
        let edited = self.edited(Kind::Series, first, "name", self.books.code(language));
        edited.unwrap_or_else(|| self.books.series_name(series))
    }

    fn series_edit(&self, id: u32, code: &str) -> Option<&Edit> {
        let edits = self.edits(Kind::Work, id);
        let edits = edits.filter(|edit| edit.field == "series" && !edit.removed);
        let fitting = edits.filter(|edit| [code, ""].contains(&edit.language.as_str()));
        fitting.max_by_key(|edit| !edit.language.is_empty())
    }

    fn volume_place(&self, edition: &BookEdition) -> Option<(&str, u32)> {
        let (id, code) = (self.id(edition), self.code(edition));
        if let Some(edit) = self.series_edit(id, code) {
            return Some((&edit.value, edit.detail.parse().unwrap_or(0)));
        }
        let series = edition.series()?;
        let name = self.series_name(series, edition.language);
        let is_removed = |name| self.removes(Kind::Work, id, "series", code, name);
        let is_gone = is_removed(name) || is_removed(self.books.series_name(series));
        (!is_gone).then_some((name, edition.position))
    }

    fn names_series(&self, series: u32, language: u8, name: &str) -> bool {
        let name = name.to_lowercase();
        let names = [self.books.series_name(series), self.series_name(series, language)];
        names.iter().any(|known| known.to_lowercase() == name)
    }

    fn series_named(&self, name: &str, language: u8) -> Option<u32> {
        let query = Query::new(&self.books, name);
        let hits = query.search(SERIES_HITS, |_, edition| edition.series().is_some());
        let series =
            hits.iter().filter_map(|hit| self.books.edition(hit.edition).series());
        series.into_iter().find(|&series| self.names_series(series, language, name))
    }

    pub fn series_of(&self, edition: &BookEdition) -> Option<SeriesOf<'_>> {
        let (name, position) = self.volume_place(edition)?;
        let language = edition.language;
        let own = edition.series().filter(|&own| self.names_series(own, language, name));
        let series = own.or_else(|| self.series_named(name, language))?;
        let is_named = |name: &str| self.names_series(series, language, name);
        let code = self.code(edition);
        let added = self.edits.volumes().into_iter().filter(|(_, edit)| {
            is_named(&edit.value) && [code, ""].contains(&edit.language.as_str())
        });
        let added = added.filter_map(|(id, _)| self.books.group(id));
        let known = self.books.volumes(series).iter().map(|&[_, group]| group);
        let mut volumes: Vec<(u32, u32)> = Vec::new();
        for number in
            known.chain(added).map(|group| self.books.shown(group, Some(language)))
        {
            let volume = self.books.edition(number);
            let is_merged = self.edits.merged_into(Kind::Work, self.id(volume)).is_some();
            let place = self.volume_place(volume).filter(|&(name, _)| is_named(name));
            let is_known = volumes.iter().any(|&(_, known)| known == number);
            if let Some((_, position)) = place.filter(|_| !is_merged && !is_known) {
                volumes.push((position, number));
            }
        }
        volumes.sort_by_key(|&(position, _)| (position == 0, position));
        (!volumes.is_empty()).then(|| SeriesOf {
            name: self.series_name(series, language),
            id: self.books.id(self.books.volumes(series)[0][1]),
            position,
            volumes,
        })
    }

    fn series_place(&self, edition: &BookEdition) -> Option<SeriesPlace> {
        let series = self.series_of(edition)?;
        let place =
            series.volumes.iter().position(|&(position, _)| position == series.position);
        let volume = |place: Option<usize>| {
            let (_, number) = series.volumes.get(place?)?;
            Some(self.id(self.books.edition(*number)))
        };
        Some(SeriesPlace {
            id: series.id,
            name: series.name.to_string(),
            position: series.position,
            previous: volume(place.and_then(|place| place.checked_sub(1))),
            next: volume(place.map(|place| place + 1)),
        })
    }

    pub fn similar_editions(
        &self,
        number: u32,
        excluded: &[u32],
        limit: usize,
    ) -> Vec<u32> {
        let (edition, card) = self.card(number);
        let language = &self.books.languages[usize::from(edition.language)];
        let mut own = [0.0; 256];
        for &tag in card.tags {
            own[usize::from(tag)] = language.importance(tag);
        }
        let own_norm = own.iter().sum::<f32>().sqrt();
        let required = SHARED_CATEGORIES.map(|category| {
            let is_category = |tag: &&u8| {
                language
                    .tag(u32::from(**tag))
                    .is_some_and(|known| known.category == category)
            };
            card.tags.iter().filter(is_category).copied().collect::<Vec<u8>>()
        });
        let fits = |tags: &[u8]| {
            let shares = |wanted: &Vec<u8>| wanted.iter().any(|tag| tags.contains(tag));
            required.iter().all(|wanted| wanted.is_empty() || shares(wanted))
        };
        let others = self.books.popular(edition.language).iter();
        let others = others.filter(|other| other.edition != number && fits(&other.tags));
        let scored = others.filter_map(|other| {
            let shared: f32 = other.tags.iter().map(|&tag| own[usize::from(tag)]).sum();
            let similarity = shared / (own_norm * other.norm).max(f32::EPSILON);
            let score = SIMILARITY * similarity + (1.0 - SIMILARITY) * other.popularity;
            (similarity >= MIN_SIMILARITY)
                .then_some((score.to_bits(), Reverse(other.edition)))
        });
        let mut scored: BinaryHeap<(u32, Reverse<u32>)> = scored.collect();
        let mut authors: HashSet<u32> =
            card.credits.iter().map(|&credit| self.books.credit_author(credit)).collect();
        let mut titles = HashSet::from([card.title.to_lowercase()]);
        let best = std::iter::from_fn(|| scored.pop()).map(|(_, Reverse(other))| other);
        let fresh = best.filter(|&other| {
            let edition = self.books.edition(other);
            let card = self.books.card(edition);
            let author = card.credits.first();
            let author =
                author.map_or(u32::MAX, |&credit| self.books.credit_author(credit));
            !edition.is_companion()
                && !excluded.contains(&edition.group)
                && self.edits.merged_into(Kind::Work, self.id(edition)).is_none()
                && authors.insert(author)
                && titles.insert(card.title.to_lowercase())
        });
        fresh.take(limit).collect()
    }

    pub fn recommended_editions(
        &self,
        seeds: &[u32],
        wanted: Option<u8>,
        limit: usize,
    ) -> Vec<u32> {
        let groups: Vec<u32> =
            seeds.iter().map(|&seed| self.books.edition(seed).group).collect();
        let mut scores: HashMap<u32, (f64, u32)> = HashMap::new();
        for &seed in seeds {
            let similar = self.similar_editions(seed, &groups, limit.saturating_mul(3));
            for (rank, other) in similar.into_iter().enumerate() {
                let group = self.books.edition(other).group;
                let shown =
                    wanted.and_then(|language| self.books.member(group, language));
                let entry = scores.entry(group).or_insert((0.0, shown.unwrap_or(other)));
                entry.0 += 1.0 / (RANK_DAMPING + rank as f64);
            }
        }
        let mut ranked: Vec<(f64, u32)> = scores.into_values().collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut authors = HashSet::new();
        let fresh = ranked.into_iter().map(|(_, number)| number).filter(|&number| {
            let credit =
                self.books.card(self.books.edition(number)).credits.first().copied();
            authors.insert(credit.map(|credit| self.books.credit_author(credit)))
        });
        fresh.take(limit).collect()
    }

    pub fn named_authors(&self, found: &[u32], query: &str) -> Vec<(u32, &str)> {
        let wanted = tokenize(query);
        let mut authors: Vec<(u32, &str)> = Vec::new();
        for &number in found.iter().filter(|&&number| number < ADDED) {
            let (edition, card) = self.card(number);
            for (author, name) in self.authors(edition, &card) {
                let is_known = authors.iter().any(|(known, _)| *known == author);
                if !is_known && is_named(&wanted, name) {
                    authors.push((author, name));
                }
            }
        }
        authors
    }

    fn found(
        &self,
        query: &str,
        wanted: usize,
        accepts: impl Fn(u32) -> bool,
    ) -> Vec<u32> {
        let hits =
            Query::new(&self.books, query).search(wanted, |number, _| accepts(number));
        hits.iter().map(|hit| hit.edition).collect()
    }

    fn found_with_added(
        &self,
        query: &str,
        wanted: usize,
        accepts: impl Fn(u32) -> bool,
        accepts_added: impl Fn(&Book) -> bool,
    ) -> Vec<u32> {
        if let Some(key) = isbn_key(query) {
            let is_accepted = |number: &u32| match added_number(*number) {
                Some(added) => accepts_added(&self.added_book(added)),
                None => accepts(*number),
            };
            return self.isbn_number(key).filter(is_accepted).into_iter().collect();
        }
        let [mut found, partial] = self.found_added(query, accepts_added);
        found.extend(self.found(query, wanted, accepts));
        found.extend(partial);
        found.truncate(wanted);
        found
    }

    fn isbn_number(&self, key: u32) -> Option<u32> {
        if let Some(id) = self.edits.book_of(&isbn13(key)) {
            let group = self.books.group(self.current_work(id)?)?;
            return Some(self.books.shown(group, None));
        }
        let has_isbn = |number: &u32| {
            let mut edits = self.edits(Kind::New, *number);
            edits.any(|edit| {
                edit.field == "isbn"
                    && !edit.removed
                    && isbn_key(&edit.value) == Some(key)
            })
        };
        let added = self.edits.new_books().into_iter().find(has_isbn);
        added.map(|number| ADDED + number).or_else(|| self.books.isbn(key))
    }
}

impl Snapshot {
    pub fn search(&self, query: &str, options: Options) -> Answer<Page> {
        let filter = self.filter(&options)?;
        let query = query.trim();
        if options.sort == Some(Sort::Random) {
            return Ok(self.random(query, &filter, limit(&options, DEFAULT_LIMIT)?));
        }
        if query.is_empty() {
            return self.browsed(&filter, options);
        }
        let paging = short_paging(&options)?;
        if !Sort::is_popular(options.sort) && isbn_key(query).is_none() {
            let mut found = self.strong_matches(query, &filter);
            self.sort(&mut found, options.sort);
            let added = self.found_added(query, |book| self.accepts_added(&filter, book));
            found.extend(added.into_iter().flatten());
            return Ok(Page::counted(found, paging).map(|number| self.book(number)));
        }
        let wanted = (paging.0 + paging.1 + 1).min(MAX_BOOKS);
        let found = self.found_with_added(
            query,
            wanted,
            |number| self.accepts(&filter, number),
            |book| self.accepts_added(&filter, book),
        );
        Ok(self.page(found.into_iter(), paging))
    }

    fn strong_matches(&self, query: &str, filter: &Filter) -> Vec<u32> {
        let accepts = |number, _: &BookEdition| self.accepts(filter, number);
        let hits = Query::new(&self.books, query).search(MAX_BOOKS, accepts);
        let least = hits.first().map_or(0.0, |best| best.score * STRONG_MATCH);
        let strong = hits.iter().filter(|hit| hit.score >= least);
        strong.map(|hit| hit.edition).collect()
    }

    fn browsed(&self, filter: &Filter, options: Options) -> Answer<Page> {
        let is_popular = Sort::is_popular(options.sort);
        if let Some(language) = filter.language.filter(|_| is_popular) {
            let total = Some(self.count(filter, language));
            return Ok(Page {
                total,
                ..self.page(self.browse(filter), paging(&options)?)
            });
        }
        let paging = short_paging(&options)?;
        let mut found: Vec<u32> = self.browse(filter).take(MAX_BOOKS).collect();
        self.sort(&mut found, options.sort);
        Ok(Page::counted(found, paging).map(|number| self.book(number)))
    }

    fn random(&self, query: &str, filter: &Filter, limit: usize) -> Page {
        let mut found = match query {
            "" => self.popular_of_each_language(filter),
            query => self.strong_matches(query, filter),
        };
        self.sort(&mut found, Some(Sort::Random));
        let mut seen = HashSet::new();
        found.retain(|&number| seen.insert(self.books.edition(number).group));
        found.truncate(limit);
        Page { results: self.list(&found), ..Page::default() }
    }

    fn popular_of_each_language(&self, filter: &Filter) -> Vec<u32> {
        if filter.author.is_some() || filter.language.is_some() {
            return self.browse(filter).take(RANDOM_DEPTH).collect();
        }
        let languages = 0..self.books.languages.len() as u8;
        let popular = languages.flat_map(|language| {
            self.listed(filter, language, MOST_READ).take(RANDOM_DEPTH)
        });
        popular.collect()
    }

    pub fn suggest(&self, query: &str, options: Options) -> Answer<Vec<Suggestion>> {
        let language = self.wanted_language(&options)?;
        let limit = limit(&options, DEFAULT_SUGGESTIONS)?;
        let query = query.trim_start();
        let code = language.map(|language| self.books.code(language));
        let found = self.found_with_added(
            query,
            limit,
            |number| {
                let edition = self.books.edition(number);
                language.is_none_or(|wanted| edition.language == wanted)
            },
            |book| code.is_none_or(|code| code == book.language),
        );
        let authors =
            self.named_authors(&found, query).into_iter().take(SUGGESTED_AUTHORS);
        let authors = authors.map(|(author, name)| Suggestion {
            kind: "author",
            id: self.author_number(author),
            label: name.to_string(),
            ..Suggestion::default()
        });
        let books = found.iter().map(|&number| {
            let book = self.book(number);
            Suggestion {
                kind: "work",
                id: book.id,
                label: book.title,
                language: Some(book.language),
                author: book.authors.into_iter().next().map(|author| author.name),
                year: book.year,
            }
        });
        Ok(authors.chain(books).take(limit).collect())
    }

    fn current_group(&self, id: u32) -> Option<u32> {
        self.books.group(self.current_work(id)?)
    }

    pub fn works(&self, ids: &[&str], options: Options) -> Answer<Batch<Book>> {
        let language = self.wanted_language(&options)?;
        Ok(batch(ids, |id| {
            let id = self.current_work(id)?;
            if let Some(added) = added_number(id) {
                return Some(self.added_book(added));
            }
            Some(self.book(self.books.shown(self.books.group(id)?, language)))
        }))
    }

    pub fn authors_of(&self, ids: &[&str]) -> Batch<AuthorHit> {
        batch(ids, |id| {
            let id = self.current_author(id).unwrap_or(id);
            Some(self.author_hit(self.books.author_of_number(id)?))
        })
    }

    pub fn ids_of_record(&self, kind: FactKind, record: &str) -> Answer<Vec<String>> {
        let Some((source, id)) = record.split_once(':') else {
            return Err(Error::invalid("record must be like ol:OL893414W"));
        };
        let ids: Vec<u32> = if source == OPEN_LIBRARY {
            open_library_number(kind, id).into_iter().collect()
        } else {
            let crawl = self.crawl.as_ref().ok_or_else(|| Error::unavailable("Crawl"))?;
            let found = crawl.find(source, kind, id).into_iter();
            found.filter(|(target, _)| *target == kind).map(|(_, id)| id).collect()
        };
        let mut known: Vec<u32> =
            ids.into_iter().filter_map(|id| self.current_id(kind, id)).collect();
        known.sort_unstable();
        known.dedup();
        match known.is_empty() {
            true => Err(Error::not_found("Record")),
            false => Ok(known.iter().map(u32::to_string).collect()),
        }
    }

    fn current_id(&self, kind: FactKind, id: u32) -> Option<u32> {
        match kind {
            FactKind::Book => self.current_work(id),
            FactKind::Series => self.current_series(id),
            FactKind::Author => {
                let author = self.books.author_of_number(id)?;
                Some(self.current_author(id).unwrap_or(self.author_number(author)))
            }
        }
    }

    pub fn recommend(&self, ids: &[u32], options: Options) -> Answer<Vec<Book>> {
        let limit = limit(&options, DEFAULT_SIMILAR)?;
        let language = self.wanted_language(&options)?;
        let groups = ids.iter().filter_map(|&id| self.current_group(id));
        let seeds: Vec<u32> =
            groups.map(|group| self.books.shown(group, language)).collect();
        if ids.iter().all(|&id| self.current_work(id).is_none()) {
            return Err(Error::not_found("Work"));
        }
        Ok(self.list(&self.recommended_editions(&seeds, language, limit)))
    }

    pub fn isbn(&self, isbn: &str) -> Answer<IsbnMatch> {
        let key = isbn_key(isbn).ok_or_else(|| Error::invalid("not a valid ISBN"))?;
        let found = self.isbn_number(key).ok_or_else(|| Error::not_found("ISBN"))?;
        Ok(IsbnMatch { isbn: isbn_forms(key), book: self.book(found) })
    }

    pub fn isbns(&self, isbns: &[&str]) -> Isbns {
        let mut found = Isbns::default();
        for &isbn in isbns {
            let Some(key) = isbn_key(isbn) else {
                found.invalid.push(isbn.to_string());
                continue;
            };
            match self.isbn_number(key) {
                Some(number) => found
                    .results
                    .push(IsbnMatch { isbn: isbn_forms(key), book: self.book(number) }),
                None => found.missing.push(isbn_forms(key)),
            }
        }
        found
    }

    fn page_of_named<T>(
        &self,
        paging: (usize, usize),
        find: impl Fn(usize) -> (usize, Vec<T>),
    ) -> Page<T> {
        let (books, named) = find(SEARCHED);
        let is_enough = books < SEARCHED || named.len() > paging.0 + paging.1;
        let named = if is_enough { named } else { find(MAX_BOOKS).1 };
        Page::of(named.into_iter(), paging)
    }

    pub fn search_authors(
        &self,
        query: &str,
        options: Options,
    ) -> Answer<Page<AuthorHit>> {
        let query = query.trim();
        let found = self.page_of_named(short_paging(&options)?, |depth| {
            let books = self.found(query, depth, |_| true);
            (books.len(), self.named_authors(&books, query))
        });
        Ok(found.map(|(index, _)| self.author_hit(index)))
    }

    fn author_hit(&self, index: u32) -> AuthorHit {
        let author = self.books.author(index);
        AuthorHit {
            id: author.number,
            name: self.author_name(index, None).to_string(),
            work_count: self.books.author_works(index).len() as u32,
            born: known_number(author.born),
            photo: self.photo_path(author.number).is_some(),
        }
    }

    pub fn author(&self, id: u32, options: Options) -> Answer<AuthorView> {
        let language = self.wanted_language(&options)?;
        let index = self.author_index(id)?;
        let author = self.books.author(index);
        let name = self.author_name(index, language);
        let person = self.books.person(index);
        let about = self.author_about(author.number);
        let code = language.map_or("en", |language| self.books.code(language));
        let (bio, translated) = self.bio(author.number, &person, code);
        let legal_name =
            about.value("legal_name").filter(|legal| name_key(legal) != name_key(name));
        Ok(AuthorView {
            id: author.number,
            name: name.to_string(),
            work_count: self.books.author_works(index).len() as u32,
            names: aliases(
                name,
                legal_name.unwrap_or_default(),
                &person.names,
                &about.values("pseudonym"),
            ),
            legal_name: owned(legal_name),
            born: life_year(about.value("born"), author.born),
            died: life_year(about.value("died"), author.died),
            birth_date: owned(about.value("born")),
            death_date: owned(about.value("died")),
            birthplace: owned(about.value("birthplace")),
            deathplace: owned(about.value("deathplace")),
            bios: self.other_bios(author.number, &person, code, &bio),
            bio: filled(&bio),
            translated,
            photo: self.photo_path(author.number).is_some(),
            records: records(&person.identifiers),
            nationality: about.owned("nationality"),
            occupations: about.occupations(),
            education: about.owned("education"),
            writing_languages: about.owned("writing_language"),
            influences: about.owned("influence"),
            movements: about.owned("movement"),
            awards: awards(&about),
            links: links(&about),
        })
    }

    pub fn author_works(&self, id: u32, options: Options) -> Answer<Page> {
        if options.sort == Some(Sort::Random) {
            return Err(Error::invalid("sort=random is only for /api/v1/search"));
        }
        let paging = paging(&options)?;
        let filter = self.filter(&options)?;
        let index = self.author_index(id)?;
        let mut works = self.author_editions(index, filter.language);
        works.retain(|&number| self.accepts(&filter, number));
        self.sort(&mut works, options.sort);
        Ok(Page::counted(works, paging).map(|number| self.book(number)))
    }

    pub fn search_series(
        &self,
        query: &str,
        options: Options,
    ) -> Answer<Page<SeriesHit>> {
        let language = self.wanted_language(&options)?;
        let is_wanted = |number: u32| {
            let edition = self.books.edition(number);
            edition.series().is_some()
                && language.is_none_or(|wanted| edition.language == wanted)
        };
        Ok(self.page_of_named(short_paging(&options)?, |depth| {
            let books = self.found(query.trim(), depth, is_wanted);
            (books.len(), self.series_hits(&books))
        }))
    }

    fn series_hits(&self, books: &[u32]) -> Vec<SeriesHit> {
        let mut seen = HashSet::new();
        let found = books.iter().filter_map(|&number| {
            let edition = self.books.edition(number);
            let series = self.series_of(edition)?;
            seen.insert(series.id).then(|| SeriesHit {
                id: series.id,
                name: series.name.to_string(),
                language: self.code(edition).to_string(),
                volumes: series.volumes.len() as u32,
            })
        });
        found.collect()
    }

    pub fn series(&self, id: u32, options: Options) -> Answer<SeriesView> {
        let language = self.wanted_language(&options)?;
        let group = self.books.group(id).ok_or_else(|| Error::not_found("Series"))?;
        let preferred = language.and_then(|language| self.books.member(group, language));
        let members = self.books.members(group).iter().copied();
        let mut editions = preferred.into_iter().chain(members);
        let series =
            editions.find_map(|number| self.series_of(self.books.edition(number)));
        let series = series.ok_or_else(|| Error::not_found("Series"))?;
        let first = self.books.edition(series.volumes[0].1);
        let volumes = series.volumes.iter();
        let volume = |&(position, number)| Volume { book: self.book(number), position };
        Ok(SeriesView {
            id: series.id,
            name: series.name.to_string(),
            language: self.code(first).to_string(),
            works: volumes.map(volume).collect(),
        })
    }

    pub fn tags(&self, options: Options) -> Answer<Vec<CatalogueTag>> {
        let language = self.wanted_language(&options)?.unwrap_or(0);
        let tags = self.books.languages[usize::from(language)].tags.iter();
        let mut tags: Vec<_> = tags.filter(|tag| tag.works > 0).collect();
        tags.sort_by_key(|tag| (Reverse(tag.works), &tag.slug));
        Ok(tags.into_iter().map(|tag| self.catalogue_tag(language, tag)).collect())
    }

    fn catalogue_tag(&self, language: u8, tag: &books::Tag) -> CatalogueTag {
        CatalogueTag {
            slug: tag.slug.clone(),
            label: tag.label.clone(),
            category: tag.category.clone(),
            language: self.books.code(language).to_string(),
            work_count: tag.works,
        }
    }

    pub fn tag_of(&self, language: u8, slug: &str) -> Option<&books::Tag> {
        let mut tags = self.books.languages[usize::from(language)].tags.iter();
        tags.find(|tag| tag.slug == slug && tag.works > 0)
    }

    pub fn tag(&self, slug: &str, options: Options) -> Answer<Vec<CatalogueTag>> {
        let wanted = self.wanted_language(&options)?;
        let languages = 0..self.books.languages.len() as u8;
        let languages =
            languages.filter(|&code| wanted.is_none_or(|known| known == code));
        let found = languages.filter_map(|language| {
            Some(self.catalogue_tag(language, self.tag_of(language, slug)?))
        });
        let mut found: Vec<CatalogueTag> = found.collect();
        found.sort_by_key(|tag| Reverse(tag.work_count));
        match found.is_empty() {
            true => Err(Error::not_found("Tag")),
            false => Ok(found),
        }
    }

    pub fn languages(&self) -> Vec<LanguageView> {
        let languages = self.books.languages.iter().zip(0..);
        let languages = languages.map(|(language, index)| LanguageView {
            language: language.code.clone(),
            name: english_name(&language.code).to_string(),
            work_count: self.books.listed(index).len() as u32,
        });
        let mut languages: Vec<LanguageView> = languages.collect();
        languages.sort_by_key(|language| Reverse(language.work_count));
        languages
    }

    pub fn facts(
        &self,
        kind: FactKind,
        id: u32,
        site: Option<&str>,
    ) -> Answer<FactsView> {
        let crawl = self.crawl.as_ref().ok_or_else(|| Error::unavailable("Crawl"))?;
        let rows = crawl.target(kind, id);
        if rows.is_empty() && self.current_id(kind, id).is_none() {
            return Err(Error::not_found("Entry"));
        }
        let rows =
            rows.into_iter().filter(|row| site.is_none_or(|site| row.site == site));
        let records = rows.map(site_record).collect();
        Ok(FactsView { kind: fact_kind_name(kind), id, records })
    }

    pub fn find_facts(
        &self,
        site: &str,
        kind: Option<FactKind>,
        id: &str,
    ) -> Answer<Vec<FactsView>> {
        let crawl = self.crawl.as_ref().ok_or_else(|| Error::unavailable("Crawl"))?;
        let kinds = FactKind::ALL
            .into_iter()
            .filter(|&known| kind.is_none_or(|kind| kind == known));
        let mut found = Vec::new();
        for entry in kinds.flat_map(|kind| crawl.find(site, kind, id)) {
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
        let views =
            found.into_iter().map(|(kind, number)| self.facts(kind, number, Some(site)));
        views.collect()
    }

    pub fn suspects(
        &self,
        kind: Option<FactKind>,
        check: Option<&str>,
        start: u32,
        limit: u32,
    ) -> Answer<Suspects<'_>> {
        let crawl = self.crawl.as_ref().ok_or_else(|| Error::unavailable("Crawl"))?;
        if check.is_some_and(|check| !CHECKS.contains(&check)) {
            let known = CHECKS.join(", ");
            return Err(Error::invalid(format!("check must be one of {known}")));
        }
        let mut checks = BTreeMap::new();
        for suspect in &crawl.suspects {
            *checks.entry(suspect.check.as_str()).or_default() += 1;
        }
        let fitting = crawl.suspects.iter().filter(|suspect| {
            kind.is_none_or(|kind| suspect.kind == kind)
                && check.is_none_or(|check| suspect.check == check)
        });
        let total = fitting.clone().count();
        let results = fitting.skip(start as usize).take(limit as usize);
        let results = results.map(|suspect| SuspectView {
            kind: fact_kind_name(suspect.kind),
            id: suspect.id,
            check: &suspect.check,
            detail: &suspect.detail,
        });
        let next = start.saturating_add(limit);
        let next = ((next as usize) < total).then_some(next);
        Ok(Suspects { checks, total, results: results.collect(), next })
    }

    pub fn changes(&self, since: u64, options: Options) -> Answer<Changes> {
        let mut changes = self.edits.changes();
        changes.retain(|change| change.changed >= since);
        changes.sort_by_key(|change| (change.changed, change.kind, change.id));
        let page = Page::counted(changes, paging(&options)?);
        Ok(Changes { catalogue: self.books.release.clone(), page })
    }

    pub fn work_editions(&self, id: u32, options: Options) -> Answer<Page<Edition>> {
        let mut editions = match added_number(id) {
            Some(added) => self.added_work(added, &options)?.editions,
            None => self.all_editions(id, self.chosen(id, &options)?),
        };
        let wanted = options.language.filter(|code| !code.is_empty());
        editions
            .retain(|edition| wanted.is_none() || edition.language.as_deref() == wanted);
        Ok(Page::counted(editions, paging(&options)?))
    }

    pub fn work(&self, id: u32, options: Options) -> Answer<WorkView> {
        if let Some(added) = added_number(id) {
            return self.added_work(added, &options);
        }
        let number = self.chosen(id, &options)?;
        let (edition, _) = self.card(number);
        let code = self.code(edition);
        let details = self.details(number);
        let about = self.work_about(id);
        let (description, translated) = self.description(edition, &details);
        let members = self.books.members(edition.group).iter().map(|&member| {
            let (edition, card) = self.card(member);
            LanguageTitle {
                language: self.code(edition).to_string(),
                title: card.title.to_string(),
            }
        });
        let first_published = about.first("first_published").and_then(|fact| fact.year);
        let series = self.series_place(edition);
        let book = self.book(number);
        let earliest = first_year(book.year, &about);
        let original_title = filled(&details.original_title)
            .or_else(|| owned(about.value("original_title")))
            .filter(|title| {
                title.eq_ignore_ascii_case(&book.title)
                    || !is_series_name(title, series.as_ref())
            });
        let count = |field| about.value(field).and_then(|value| value.parse().ok());
        let adaptations = about.all("adaptation").map(|fact| Adaptation {
            title: fact.value.clone(),
            medium: filled(&fact.detail),
            year: fact.year,
        });
        let related = about.all("related_work").map(|fact| RelatedWork {
            title: fact.value.clone(),
            relation: filled(&fact.detail),
        });
        let printings = details.printings().map(|known| printing(known, code));
        let rows = self.crawled(FactKind::Book, id);
        let mut printings: Vec<Edition> = printings.collect();
        complete(&mut printings, &rows, Some(code), earliest, |isbn| {
            self.is_own_isbn(id, isbn)
        });
        let editions = self.editions(id, printings);
        Ok(WorkView {
            book,
            languages: members.collect(),
            description: (!description.is_empty()).then(|| text(code, description)),
            translated,
            descriptions: texts(&details.descriptions, &about, "summary"),
            titles: texts(&details.titles, &about, "title_translation"),
            original_title,
            original_language: owned(about.value("original_language")),
            first_published: first_published
                .filter(|&year| year != i32::from(edition.year)),
            tags: self.work_tags(number, &details.themes, &about),
            series,
            translators: translators(&details, &about, code),
            contributors: contributors(&details, &about),
            records: records(&details.identifiers),
            isbns: details.isbns.iter().map(|&key| isbn13(key)).collect(),
            buy: offers(&rows, &editions, code),
            editions,
            form: owned(about.value("form")),
            audience: owned(about.value("audience")),
            pages: count("page_count"),
            words: count("word_count"),
            narration: owned(about.value("narration")),
            pace: owned(about.value("pace")),
            settings: about.owned("setting_place"),
            periods: about.owned("setting_period"),
            characters: about.owned("main_character"),
            content_notes: about.owned("content_note"),
            adaptations: adaptations.collect(),
            related: related.collect(),
            awards: awards_since(&about, earliest),
            links: links(&about),
        })
    }

    /// The editions in every language, while a work has only those in its own. Languages
    /// can claim the same ISBN, then the one of the given book counts.
    pub fn all_editions(&self, id: u32, number: u32) -> Vec<Edition> {
        let members = self.books.members(self.books.edition(number).group);
        let others = members.iter().copied().filter(|&member| member != number);
        let mut editions = Vec::new();
        for member in std::iter::once(number).chain(others) {
            let code = self.code(self.books.edition(member));
            let details = self.details(member);
            editions.extend(details.printings().map(|known| {
                let edition = printing(known, code);
                let language = edition.language.or_else(|| filled(code));
                Edition { language, ..edition }
            }));
        }
        let mut seen = HashSet::new();
        editions.retain(|edition| {
            edition.isbn.as_ref().is_none_or(|isbn| seen.insert(isbn.clone()))
        });
        let rows = self.crawled(FactKind::Book, id);
        let first = first_year(self.book(number).year, &self.work_about(id));
        complete(&mut editions, &rows, None, first, |isbn| self.is_own_isbn(id, isbn));
        self.editions(id, editions)
    }

    fn editions(&self, id: u32, mut editions: Vec<Edition>) -> Vec<Edition> {
        let mut edits: Vec<&Edit> = self.edits(Kind::Edition, id).collect();
        edits.sort_by_key(|edit| edit.field == "isbn");
        for edit in edits {
            let is_edited = |known: &Edition| known.isbn.as_ref() == Some(&edit.detail);
            if edit.removed {
                if edit.field == "isbn" {
                    editions.retain(|known| !is_edited(known));
                }
                continue;
            }
            let place = editions.iter().position(is_edited).unwrap_or_else(|| {
                editions.push(Edition {
                    isbn: Some(edit.detail.clone()),
                    ..Edition::default()
                });
                editions.len() - 1
            });
            edit_edition(&mut editions[place], &edit.field, &edit.value);
        }
        editions
    }

    /// Whether a text is an ISBN that no other book of the catalogue has.
    fn is_own_isbn(&self, id: u32, isbn: &str) -> bool {
        let Some(key) = isbn_key(isbn).filter(|&key| isbn13(key) == isbn) else {
            return false;
        };
        self.isbn_number(key).is_none_or(|number| self.book(number).id == id)
    }

    fn work_tags(&self, number: u32, themes: &[u32], about: &About) -> Vec<Tag> {
        let (edition, card) = self.card(number);
        let own = self.language_of(edition);
        let numbers = card.tags.iter().map(|&tag| u32::from(tag));
        let known = numbers.chain(themes.iter().copied()).filter_map(|tag| own.tag(tag));
        let mut tags: Vec<Tag> = known
            .map(|tag| Tag { slug: tag.slug.clone(), label: tag.label.clone() })
            .collect();
        for fact in about.all("tag") {
            let slug = slug(&fact.value);
            if !is_tagged(&tags, &slug) {
                tags.push(Tag { label: humanized(&fact.value), slug });
            }
        }
        tags
    }
}

/// Whether the tags say all words of another one, as fantasy and magic say
/// `fantasy-magic`.
fn is_tagged(tags: &[Tag], slug: &str) -> bool {
    let words: Vec<&str> = slug.split('-').collect();
    let parts = tags.iter().map(|tag| tag.slug.split('-').collect::<Vec<_>>());
    let parts: Vec<&str> = parts
        .filter(|part| part.iter().all(|word| words.contains(word)))
        .flatten()
        .collect();
    words.iter().all(|word| parts.contains(word))
}

/// Book websites name the translators into every language, so a page in the original
/// language shows only those of its own editions.
fn translators(details: &Details, about: &About, code: &str) -> Vec<String> {
    let given = details.translators.iter().map(String::as_str);
    let is_original = about.value("original_language") == Some(code);
    let named = about.values("translator").into_iter().filter(|_| !is_original);
    let mut names: Vec<String> = Vec::new();
    for name in given.chain(named) {
        let words = name_words(name);
        let is_within =
            |known: &String| words.iter().all(|word| name_words(known).contains(word));
        if words.is_empty() || names.iter().any(is_within) {
            continue;
        }
        names.retain(|known| !name_words(known).iter().all(|word| words.contains(word)));
        names.push(name.to_string());
    }
    names
}

fn in_language<'a>(bio: &'a str, code: &str) -> &'a str {
    let parts = bio.split("----").map(|part| part.trim_matches(['-', ' ', '\n']));
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    let score = |part: &&str| {
        let latin = latin_share(part);
        let fits = match code {
            "en" => english_share(part),
            _ if NON_LATIN.contains(&code) => 1.0 - latin,
            _ => latin,
        };
        (fits * 1000.0) as u32
    };
    match parts.len() {
        0 | 1 => bio,
        _ => parts.into_iter().max_by_key(score).unwrap_or(bio),
    }
}

fn latin_share(text: &str) -> f32 {
    let letters = text.chars().filter(|letter| letter.is_alphabetic());
    let (latin, all) = letters.fold((0, 0), |(latin, all), letter| {
        (latin + usize::from(u32::from(letter) < 0x250), all + 1)
    });
    latin as f32 / all.max(1) as f32
}

fn english_share(text: &str) -> f32 {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    let english = words.iter().filter(|word| ENGLISH_WORDS.contains(&word.as_str()));
    english.count() as f32 / words.len().max(1) as f32
}

fn name_words(name: &str) -> Vec<String> {
    let name = name.to_lowercase().replace([',', '.'], " ");
    name.split_whitespace().map(str::to_string).collect()
}

/// Whether two names have the same words, as `Brontë, Emily` and `Emily Bronte`.
fn is_same_name(left: &str, right: &str) -> bool {
    let [mut left, mut right] = [left, right].map(tokenize);
    left.sort();
    right.sort();
    left == right
}

fn contributors(details: &Details, about: &About) -> Vec<Contributor> {
    let contributor =
        |role: &str, name: &str| Contributor { role: role.into(), name: name.into() };
    let known = details.contributors.iter();
    let mut found: Vec<Contributor> =
        known.map(|(role, name)| contributor(role, name)).collect();
    let edited =
        about.all("contributor").map(|fact| (fact.detail.as_str(), fact.value.as_str()));
    let illustrators = about.values("illustrator").into_iter();
    for (role, name) in edited.chain(illustrators.map(|name| ("illustrator", name))) {
        if !found.iter().any(|known| is_same_name(&known.name, name)) {
            found.push(contributor(role, name));
        }
    }
    found
}

/// The contributors without the translators a page names on their own.
pub fn other_contributors(work: &WorkView) -> impl Iterator<Item = &Contributor> {
    work.contributors.iter().filter(|person| {
        let mut translators = work.translators.iter();
        person.role != "translator"
            || !translators.any(|name| is_same_name(name, &person.name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bio_in_several_languages_shows_the_wanted_part() {
        let russian =
            "Ида Мауде – писательница. ---------- Ida Maude was a writer of the sea.";
        assert_eq!(in_language(russian, "en"), "Ida Maude was a writer of the sea.");
        assert_eq!(in_language(russian, "ru"), "Ида Мауде – писательница.");
        let german =
            "Ida Maude war eine Schriftstellerin.\n----------\nIda Maude was a writer.";
        assert_eq!(in_language(german, "en"), "Ida Maude was a writer.");
        assert_eq!(in_language("Ida Maude - a writer", "en"), "Ida Maude - a writer");
    }

    #[test]
    fn links_name_every_source_and_website() {
        let row = |site: &str, url: &str, websites: &[&str]| facts::Row {
            site: site.into(),
            kind: FactKind::Book,
            id: "1".into(),
            url: url.into(),
            target: (FactKind::Book, 1),
            fetched: 0,
            facts: websites
                .iter()
                .map(|&value| facts::Fact {
                    field: "website".into(),
                    value: value.into(),
                    detail: String::new(),
                    sites: 1,
                })
                .collect(),
        };
        let websites = ["https://www.harbour.example/ida", "https://inn.example/"];
        let rows = [
            row("goodreads", "https://goodreads.example/1", &[]),
            row("fantlab", "https://fantlab.example/1", &websites),
        ];
        let found = links(&About::of_work(&rows, [].iter()));
        let labels: Vec<&str> = found.iter().map(|link| link.label.as_str()).collect();
        assert_eq!(labels, ["Goodreads", "FantLab", "harbour.example", "inn.example"]);
    }

    #[test]
    fn a_page_in_the_original_language_names_no_translators_of_websites() {
        let fact = |field: &str, value: &str| facts::Fact {
            field: field.into(),
            value: value.into(),
            detail: String::new(),
            sites: 1,
        };
        let row = facts::Row {
            site: "fantlab".into(),
            kind: FactKind::Book,
            id: "1".into(),
            url: String::new(),
            target: (FactKind::Book, 1),
            fetched: 0,
            facts: vec![fact("original_language", "en"), fact("translator", "Aro Vale")],
        };
        let about = About::of_work(&[row], [].iter());
        assert!(translators(&Details::default(), &about, "en").is_empty());
        assert_eq!(translators(&Details::default(), &about, "de"), ["Aro Vale"]);
    }

    #[test]
    fn an_award_named_twice_shows_under_its_full_name() {
        let award = |name: &str, result: &str, year: i32| Award {
            name: name.into(),
            result: Some(result.into()),
            year: (year > 0).then_some(year),
        };
        let awards = without_repeated(vec![
            award("Lantern", "nominated", 1999),
            award("Big Harbour", "listed", 2003),
            award("The Big Harbour", "won", 2003),
            award("The Glass Book Awards", "won", 0),
            award("Glass Book Awards (Glassies)", "won", 1998),
            award("Glass Book Critics Award", "won", 1998),
            award("Lantern Award for Best First Novel", "nominated", 1999),
            award("Lantern Award for Best Novel", "nominated", 1999),
            award("Lantern", "won", 1999),
            award("Harbour Prize", "won", 2000),
            award("Harbour Prize", "nominated", 2000),
            award("פרס / Vell Award", "won", 2008),
            award("Vell Award", "won", 2008),
            award("Keeper", "won", 2003),
            award("Old Keeper Awards", "won", 2003),
        ]);
        let names: Vec<&str> = awards.iter().map(|award| award.name.as_str()).collect();
        let expected = [
            "Big Harbour",
            "Glass Book Awards (Glassies)",
            "Glass Book Critics Award",
            "Lantern Award for Best First Novel",
            "Lantern Award for Best Novel",
            "Lantern",
            "Harbour Prize",
            "פרס / Vell Award",
            "Old Keeper Awards",
        ];
        assert_eq!(names, expected);
    }

    #[test]
    fn real_names_are_no_pseudonyms_and_broken_names_are_dropped() {
        let names = ["J\u{fffd}K".to_string()];
        let known = aliases("O. Vell", "Vell, O.", &names, &["for Mara Sund", "S. M."]);
        assert_eq!(known, ["Mara Sund", "S. M."]);
        let known = aliases("M. J. Sund", "Mara Sund", &[], &["O. Vell"]);
        assert_eq!(known, ["O. Vell (pseudonym)"]);
    }

    #[test]
    fn websites_fill_in_what_the_catalogue_lacks_of_an_edition() {
        let fact = |value: &str, detail: &str| facts::Fact {
            field: "edition".into(),
            value: value.into(),
            detail: detail.into(),
            sites: 1,
        };
        let row = facts::Row {
            site: "goodreads-editions".into(),
            kind: FactKind::Book,
            id: "1".into(),
            url: String::new(),
            target: (FactKind::Book, 1),
            fetched: 0,
            facts: vec![
                fact("1", "en|2001|Lund|Reprint, Paperback|210|Harbour"),
                fact("2", "en|2001|Lund|tp?Trade paperback|210|Harbour"),
                fact("4", "en|2004-05-01|Lund|ebook|190|Harbour"),
                fact("5", "fr|2005|Lund|ebook|190|Le port"),
                fact("6", "en|2006|Lund|ebook|190|Another book"),
                fact("7", "en|1970|Lund|ebook|174|Older than the book"),
                fact("8", "en|2007|L\u{fffd}nd|ebook|190|Harbour"),
            ],
        };
        let edition = |isbn: &str, format: &str| Edition {
            isbn: Some(isbn.into()),
            formats: filled(format).into_iter().collect(),
            ..Edition::default()
        };
        let mut editions =
            vec![edition("1", ""), edition("2", "ebook"), edition("3", "")];
        complete(&mut editions, &[row], Some("en"), Some(1996), |isbn| isbn != "6");
        let isbns = editions.iter().filter_map(|edition| edition.isbn.as_deref());
        assert_eq!(isbns.collect::<Vec<_>>(), ["1", "2", "3", "4", "8"]);
        assert_eq!(editions[4].publisher, None);
        let formats = editions.iter().map(|edition| edition.formats.concat());
        assert_eq!(
            formats.collect::<Vec<_>>(),
            ["paperback", "ebook", "", "ebook", "ebook"]
        );
        assert_eq!((editions[0].year, editions[3].year), (Some(2001), Some(2004)));
        assert_eq!((editions[0].pages, editions[2].pages), (Some(210), None));
    }

    #[test]
    fn tags_of_websites_keep_their_words_and_repeat_none() {
        let tag = |slug: &str| Tag { slug: slug.into(), label: String::new() };
        let tags = [tag("fantasy"), tag("magic"), tag("science-fiction")];
        assert!(is_tagged(&tags, "fantasy-magic"));
        assert!(!is_tagged(&tags, "fiction"));
        assert_eq!(slug("Children's audiobooks"), "childrens-audiobooks");
        assert_eq!(humanized("Children's audiobooks"), "Children's Audiobooks");
        assert_eq!(humanized("middle-grade"), "Middle Grade");
    }

    #[test]
    fn names_differ_by_more_than_accents_case_and_order() {
        assert!(is_same_name("Mary GrandPré", "GrandPre, Mary"));
        assert!(is_same_name("MinaLima", "Minalima"));
        assert!(!is_same_name("Mary GrandPré", "Mary Grand"));
    }

    #[test]
    fn listed_translators_are_no_other_contributors() {
        let person =
            |role: &str, name: &str| Contributor { role: role.into(), name: name.into() };
        let work = WorkView {
            translators: vec!["Ida Maude".into()],
            contributors: vec![
                person("translator", "Maude, Ida"),
                person("translator", "Aro Vale"),
                person("narrator", "Ida Maude"),
            ],
            ..WorkView::default()
        };
        let others = other_contributors(&work).map(|person| person.role.as_str());
        assert_eq!(others.collect::<Vec<_>>(), ["translator", "narrator"]);
    }

    #[test]
    fn a_translator_is_listed_once_however_written() {
        let mut details = Details::default();
        details.translators =
            vec!["Maude, Ida".into(), "Per Lund".into(), "Ida Maude".into()];
        let fact = |value: &str| facts::Fact {
            field: "translator".into(),
            value: value.into(),
            detail: String::new(),
            sites: 1,
        };
        let row = facts::Row {
            site: "isfdb".into(),
            kind: FactKind::Book,
            id: "1".into(),
            url: String::new(),
            target: (FactKind::Book, 1),
            fetched: 0,
            facts: vec![fact("Ida"), fact("Per Lund"), fact("Aro Vale")],
        };
        let about = About::of_work(&[row], [].iter());
        let names = ["Maude, Ida", "Per Lund", "Aro Vale"];
        assert_eq!(translators(&details, &about, "en"), names);
    }
}
